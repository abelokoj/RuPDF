//! Whether certificates were revoked: revocation lists (RFC 5280) and OCSP (RFC 6960).

use super::asn1::{
    self, BIT_STRING, ENUMERATED, Element, INTEGER, OCTET_STRING, SEQUENCE, SET, context,
    context_primitive,
};
use super::certificate::Certificate;
use super::key::{DigestAlgorithm, SignatureCheck};
use super::oid;

/// Maximum recursion depth when checking revocation of delegated OCSP responder certificates.
const MAX_RESPONDER_DEPTH: usize = 2;

/// Maximum age (in seconds) for a `Good` revocation statement that omits `nextUpdate`.
const MAX_OPEN_REVOCATION_AGE: i64 = 86_400;

/// What is known about the revocation of a certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RevocationStatus {
    /// No usable statement of the issuer is at hand.
    #[default]
    Unknown,
    /// The issuer states that it was not revoked, at the time of its statement.
    Good {
        /// When the statement was made, in seconds since 1970.
        as_of: i64,
    },
    /// The issuer revoked it.
    Revoked {
        /// When, in seconds since 1970.
        since: i64,
    },
}

/// Statements of issuers about certificates.
#[derive(Debug, Clone, Default)]
pub(super) struct Evidence {
    /// Revocation lists in DER form.
    pub(super) lists: Vec<Vec<u8>>,
    /// OCSP responses in DER form.
    pub(super) responses: Vec<Vec<u8>>,
}

impl Evidence {
    /// Returns what the statements say about a certificate at `validation_time`. A revocation
    /// counts most, then the newest fresh `Good` statement.
    pub(super) fn status(
        &self,
        certificate: &Certificate,
        issuer: &Certificate,
        validation_time: i64,
    ) -> RevocationStatus {
        self.status_with_depth(certificate, issuer, validation_time, 0)
    }

    fn status_with_depth(
        &self,
        certificate: &Certificate,
        issuer: &Certificate,
        validation_time: i64,
        depth: usize,
    ) -> RevocationStatus {
        let answers = self.responses.iter().map(|response| {
            self.ocsp_status(response, certificate, issuer, validation_time, depth)
        });
        let lists = self
            .lists
            .iter()
            .map(|list| list_status(list, certificate, issuer, validation_time));
        let mut found = RevocationStatus::Unknown;
        for status in answers.chain(lists).flatten() {
            found = match (found, status) {
                (
                    RevocationStatus::Revoked { since: a },
                    RevocationStatus::Revoked { since: b },
                ) => RevocationStatus::Revoked { since: a.min(b) },
                (RevocationStatus::Revoked { .. }, _) => found,
                (RevocationStatus::Good { as_of: a }, RevocationStatus::Good { as_of: b }) => {
                    RevocationStatus::Good { as_of: a.max(b) }
                }
                _ => status,
            };
        }
        found
    }

    /// Reads what an OCSP response says, if the issuer or a valid delegated responder signed it.
    fn ocsp_status(
        &self,
        response: &[u8],
        certificate: &Certificate,
        issuer: &Certificate,
        validation_time: i64,
        depth: usize,
    ) -> Option<RevocationStatus> {
        let basic = basic_response(&Element::parse(response)?)?;
        let mut outer = basic.reader();
        let signed = outer.read(SEQUENCE)?;
        let algorithm = outer.read(SEQUENCE)?;
        let signature = outer.read(BIT_STRING)?.bits()?;

        let mut parts = signed.reader();
        parts.read(context(0));
        // The name or key of the responder; its signature says more.
        parts.next()?;
        let made = parts.next()?.time()?;
        let answer = parts.read(SEQUENCE)?.reader().find_map(|answer| {
            let mut parts = answer.reader();
            let id = parts.read(SEQUENCE)?;
            names(&id, certificate, issuer).then_some(parts)
        });
        let mut answer = answer?;
        let status = answer.next()?;
        let this_update = answer.next().and_then(|time| time.time()).unwrap_or(made);
        let next_update = answer
            .enter(context(0))
            .and_then(|mut next| next.next()?.time());

        let is_signed_by = |key: &Certificate| {
            key.check_data(algorithm.raw, signed.raw, signature) == SignatureCheck::Valid
        };
        let is_authentic = is_signed_by(issuer)
            || response_certificates(response).iter().any(|responder| {
                self.is_valid_delegated_responder(
                    responder,
                    certificate,
                    issuer,
                    validation_time,
                    depth,
                ) && is_signed_by(responder)
            });
        if !is_authentic {
            return None;
        }
        match status.tag {
            tag if tag == context_primitive(0) => {
                is_fresh_good(this_update, next_update, validation_time)
                    .then_some(RevocationStatus::Good { as_of: this_update })
            }
            tag if tag == context(1) => Some(RevocationStatus::Revoked {
                since: status.reader().next()?.time()?,
            }),
            _ => None,
        }
    }

    fn is_valid_delegated_responder(
        &self,
        responder: &Certificate,
        subject: &Certificate,
        issuer: &Certificate,
        validation_time: i64,
        depth: usize,
    ) -> bool {
        if responder == subject
            || !responder.has_extended_usage(oid::USE_OCSP)
            || !responder.may_sign()
            || responder.has_unknown_critical()
            || !responder.names_issuer(issuer)
            || responder.check_signature(issuer) != SignatureCheck::Valid
        {
            return false;
        }
        let (not_before, not_after) = responder.validity();
        if validation_time < not_before || validation_time > not_after {
            return false;
        }
        if responder.has_ocsp_nocheck() {
            return true;
        }
        if depth >= MAX_RESPONDER_DEPTH {
            return false;
        }
        matches!(
            self.status_with_depth(responder, issuer, validation_time, depth + 1),
            RevocationStatus::Good { .. }
        )
    }
}

/// Checks `thisUpdate` and optional `nextUpdate` freshness for a `Good` statement at
/// `validation_time`.
fn is_fresh_good(this_update: i64, next_update: Option<i64>, validation_time: i64) -> bool {
    if this_update > validation_time {
        return false;
    }
    match next_update {
        Some(next) => next >= this_update && validation_time <= next,
        None => validation_time.saturating_sub(this_update) <= MAX_OPEN_REVOCATION_AGE,
    }
}

/// Reads what a revocation list says, if the issuer is allowed to sign CRLs and signed it.
fn list_status(
    list: &[u8],
    certificate: &Certificate,
    issuer: &Certificate,
    validation_time: i64,
) -> Option<RevocationStatus> {
    if !issuer.may_sign_crls() {
        return None;
    }
    let mut outer = Element::parse(list)?.reader();
    let signed = outer.read(SEQUENCE)?;
    let algorithm = outer.read(SEQUENCE)?;
    let signature = outer.read(BIT_STRING)?.bits()?;
    let mut parts = signed.reader();
    parts.read(INTEGER);
    let tbs_algorithm = parts.read(SEQUENCE)?;
    if tbs_algorithm.raw != algorithm.raw {
        return None;
    }
    if parts.read(SEQUENCE)?.raw != issuer.subject_name()
        || issuer.check_data(algorithm.raw, signed.raw, signature) != SignatureCheck::Valid
    {
        return None;
    }
    let this_update = parts.next()?.time()?;
    let mut rest = parts;
    let is_time = |tag| matches!(tag, asn1::UTC_TIME | asn1::GENERALIZED_TIME);
    let mut next = rest.next();
    let next_update = if let Some(part) = next.filter(|part| is_time(part.tag)) {
        let time = part.time()?;
        next = rest.next();
        Some(time)
    } else {
        None
    };
    if let Some(entries) = next.filter(|part| part.tag == SEQUENCE) {
        for entry in entries.reader() {
            let mut entry = entry.reader();
            if entry.read(INTEGER)?.content == certificate.serial_bytes() {
                let since = entry.next()?.time()?;
                return Some(RevocationStatus::Revoked { since });
            }
        }
    }
    is_fresh_good(this_update, next_update, validation_time)
        .then_some(RevocationStatus::Good { as_of: this_update })
}

/// Returns the basic response inside an OCSP response.
fn basic_response<'a>(response: &Element<'a>) -> Option<Element<'a>> {
    let mut parts = response.reader();
    // Some files store the basic response alone.
    let Some(status) = parts.read(ENUMERATED) else {
        return Some(*response);
    };
    if status.content != [0] {
        return None;
    }
    let mut content = parts.enter(context(0))?.enter(SEQUENCE)?;
    if content.read(asn1::OID)?.content != oid::OCSP_BASIC {
        return None;
    }
    Element::parse(content.read(OCTET_STRING)?.content)
}

/// Returns the certificates inside an OCSP response.
pub(super) fn response_certificates(response: &[u8]) -> Vec<Certificate> {
    let basic = Element::parse(response).and_then(|response| basic_response(&response));
    let certificates = basic.and_then(|basic| {
        let mut parts = basic.reader();
        parts.read(SEQUENCE)?;
        parts.read(SEQUENCE)?;
        parts.read(BIT_STRING)?;
        parts.enter(context(0))?.enter(SEQUENCE)
    });
    certificates
        .into_iter()
        .flatten()
        .filter_map(|certificate| Certificate::from_der(certificate.raw))
        .collect()
}

/// Returns whether a certificate ID of OCSP is about `certificate`.
fn names(id: &Element<'_>, certificate: &Certificate, issuer: &Certificate) -> bool {
    let read = || {
        let mut parts = id.reader();
        let hash = DigestAlgorithm::read(&parts.read(SEQUENCE)?)?;
        let name = parts.read(OCTET_STRING)?.content;
        let key = parts.read(OCTET_STRING)?.content;
        let serial = parts.read(INTEGER)?.content;
        Some(
            hash.digest(&[issuer.subject_name()]) == name
                && hash.digest(&[issuer.key_bits()?]) == key
                && serial == certificate.serial_bytes(),
        )
    };
    read().unwrap_or(false)
}

/// Asks about one certificate. SHA-1 only identifies the issuer here, and every server knows it.
pub(super) fn ocsp_request(certificate: &Certificate, issuer: &Certificate) -> Option<Vec<u8>> {
    let hash = DigestAlgorithm::Sha1;
    let null = asn1::encode(asn1::NULL, &[]);
    let id = asn1::sequence([
        asn1::algorithm(oid::SHA1, &null),
        asn1::octets(&hash.digest(&[issuer.subject_name()])),
        asn1::octets(&hash.digest(&[issuer.key_bits()?])),
        asn1::encode(INTEGER, certificate.serial_bytes()),
    ]);
    let request = asn1::sequence([id]);
    let list = asn1::sequence([request]);
    Some(asn1::sequence([asn1::sequence([list])]))
}

/// Returns whether data looks like a revocation list.
pub(super) fn is_revocation_list(data: &[u8]) -> bool {
    Element::parse(data).is_some_and(|list| {
        let mut parts = list.reader();
        parts
            .enter(SEQUENCE)
            .is_some_and(|mut body| body.next().is_some_and(|part| part.tag != SET))
            && parts.read(SEQUENCE).is_some()
            && parts.read(BIT_STRING).is_some()
    })
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn statements_of_the_issuer_count() {
        let [holder, root] = [testing::holder(), testing::authority()]
            .map(|issued| Certificate::from_bytes(&issued.certificate).expect("a certificate"));
        let request = ocsp_request(&holder, &root).expect("a question");
        let answer = |revoked| testing::ocsp_response(&request, revoked).expect("an answer");
        let good = Evidence {
            responses: vec![answer(None)],
            lists: vec![testing::revocation_list(99)],
        };
        let as_of = testing::NOW - 60;
        assert_eq!(
            good.status(&holder, &root, testing::NOW),
            RevocationStatus::Good { as_of }
        );
        // The answer is about another certificate.
        assert_eq!(
            good.status(&root, &holder, testing::NOW),
            RevocationStatus::Unknown
        );

        let since = testing::NOW - 100;
        let revoked = Evidence {
            responses: vec![answer(None), answer(Some(since))],
            lists: Vec::new(),
        };
        assert_eq!(
            revoked.status(&holder, &root, testing::NOW),
            RevocationStatus::Revoked { since }
        );
        let listed = Evidence {
            responses: Vec::new(),
            lists: vec![testing::revocation_list(2)],
        };
        let since = testing::NOW - 3600;
        assert_eq!(
            listed.status(&holder, &root, testing::NOW),
            RevocationStatus::Revoked { since }
        );

        let mut forged = answer(None);
        let last = forged.len() - 1;
        forged[last] ^= 1;
        let forged = Evidence {
            responses: vec![forged],
            lists: Vec::new(),
        };
        assert_eq!(
            forged.status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );
    }

    #[test]
    fn delegated_ocsp_responder_checks_validity_critical_exts_nocheck_and_freshness() {
        let [holder, root] = [testing::holder(), testing::authority()]
            .map(|issued| Certificate::from_bytes(&issued.certificate).expect("a certificate"));
        let request = ocsp_request(&holder, &root).expect("a question");
        let eku_ocsp = testing::extension(
            oid::EXTENDED_KEY_USAGE,
            &asn1::sequence([asn1::oid(oid::USE_OCSP)]),
        );
        let nocheck = testing::extension(oid::OCSP_NOCHECK, &asn1::encode(asn1::NULL, &[]));

        // 1. Valid delegated responder with id-pkix-ocsp-nocheck -> Good.
        let valid_resp = testing::issue(
            ("OCSP Responder", 10),
            testing::ROOT,
            testing::VALIDITY,
            vec![eku_ocsp.clone(), nocheck.clone()],
        );
        let resp_bytes = testing::delegated_ocsp_response(
            &request,
            &valid_resp,
            "OCSP Responder",
            None,
            testing::NOW - 60,
            Some(testing::NOW + 3600),
        )
        .expect("builds OCSP");
        let ev = Evidence {
            responses: vec![resp_bytes],
            lists: Vec::new(),
        };
        assert_eq!(
            ev.status(&holder, &root, testing::NOW),
            RevocationStatus::Good {
                as_of: testing::NOW - 60
            }
        );

        // 2. Expired delegated responder -> rejected (Unknown).
        let expired_resp = testing::issue(
            ("Expired OCSP", 11),
            testing::ROOT,
            (testing::NOW - 2 * testing::YEAR, testing::NOW - 10),
            vec![eku_ocsp.clone(), nocheck.clone()],
        );
        let expired_bytes = testing::delegated_ocsp_response(
            &request,
            &expired_resp,
            "Expired OCSP",
            None,
            testing::NOW - 60,
            Some(testing::NOW + 3600),
        )
        .expect("builds OCSP");
        assert_eq!(
            Evidence {
                responses: vec![expired_bytes],
                lists: Vec::new(),
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );

        // 3. Delegated responder with unknown critical extension -> rejected.
        let unknown_crit =
            testing::critical_extension(&[0x55, 0x1D, 0x3F], &asn1::encode(asn1::NULL, &[]));
        let crit_resp = testing::issue(
            ("Crit OCSP", 12),
            testing::ROOT,
            testing::VALIDITY,
            vec![eku_ocsp.clone(), nocheck.clone(), unknown_crit],
        );
        let crit_bytes = testing::delegated_ocsp_response(
            &request,
            &crit_resp,
            "Crit OCSP",
            None,
            testing::NOW - 60,
            Some(testing::NOW + 3600),
        )
        .expect("builds OCSP");
        assert_eq!(
            Evidence {
                responses: vec![crit_bytes],
                lists: Vec::new(),
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );

        // 4. Delegated responder WITHOUT nocheck: rejected when unverified or revoked, accepted when CRL proves Good.
        let no_nocheck = testing::issue(
            ("No-Nocheck OCSP", 13),
            testing::ROOT,
            testing::VALIDITY,
            vec![eku_ocsp],
        );
        let no_nocheck_bytes = testing::delegated_ocsp_response(
            &request,
            &no_nocheck,
            "No-Nocheck OCSP",
            None,
            testing::NOW - 60,
            Some(testing::NOW + 3600),
        )
        .expect("builds OCSP");
        assert_eq!(
            Evidence {
                responses: vec![no_nocheck_bytes.clone()],
                lists: Vec::new(),
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );
        assert_eq!(
            Evidence {
                responses: vec![no_nocheck_bytes.clone()],
                lists: vec![testing::revocation_list(13)],
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Good {
                as_of: testing::NOW - 60
            }
        );
        // Note: CRL(13) revokes responder (13) while NOT revoking holder (2), so CRL itself says
        // holder is Good, whereas OCSP alone (with responder revoked) would not make holder Good.
        // Confirming directly: if CRL is stale so only OCSP could vouch for holder, a revoked
        // responder is rejected!
        let stale_revoking_crl = testing::revocation_list_with_times(
            testing::ROOT,
            13,
            testing::NOW - 7200,
            Some(testing::NOW - 3600),
        );
        assert_eq!(
            Evidence {
                responses: vec![no_nocheck_bytes],
                lists: vec![stale_revoking_crl],
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );

        // 5. Stale OCSP (nextUpdate < validation_time) and future thisUpdate -> rejected.
        let stale_ocsp = testing::delegated_ocsp_response(
            &request,
            &valid_resp,
            "OCSP Responder",
            None,
            testing::NOW - 7200,
            Some(testing::NOW - 10),
        )
        .expect("builds stale OCSP");
        assert_eq!(
            Evidence {
                responses: vec![stale_ocsp],
                lists: Vec::new(),
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );
        let future_ocsp = testing::delegated_ocsp_response(
            &request,
            &valid_resp,
            "OCSP Responder",
            None,
            testing::NOW + 3600,
            Some(testing::NOW + 7200),
        )
        .expect("builds future OCSP");
        assert_eq!(
            Evidence {
                responses: vec![future_ocsp],
                lists: Vec::new(),
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );
    }

    #[test]
    fn crl_requires_crl_sign_key_usage_and_freshness() {
        let holder = Certificate::from_bytes(&testing::holder().certificate).expect("holder");
        // CA with keyUsage = keyCertSign ONLY (bit 5 = 0x04), missing cRLSign (bit 6 = 0x02).
        let ku_no_crl = testing::extension(oid::KEY_USAGE, &asn1::encode(BIT_STRING, &[2, 0x04]));
        let ca_bc = testing::extension(
            oid::BASIC_CONSTRAINTS,
            &asn1::sequence([asn1::encode(asn1::BOOLEAN, &[0xFF])]),
        );
        let issuer_no_crl_issued = testing::issue(
            ("No-CRL CA", 20),
            testing::ROOT,
            testing::VALIDITY,
            vec![ca_bc, ku_no_crl],
        );
        let issuer_no_crl =
            Certificate::from_bytes(&issuer_no_crl_issued.certificate).expect("ca cert");
        let crl = testing::revocation_list_with_times(
            ("No-CRL CA", 20),
            99,
            testing::NOW - 60,
            Some(testing::NOW + 3600),
        );
        assert_eq!(
            Evidence {
                responses: Vec::new(),
                lists: vec![crl],
            }
            .status(&holder, &issuer_no_crl, testing::NOW),
            RevocationStatus::Unknown
        );

        // Stale CRL from valid root (nextUpdate < validation_time) does not certify Good.
        let root = Certificate::from_bytes(&testing::authority().certificate).expect("root");
        let stale_crl = testing::revocation_list_with_times(
            testing::ROOT,
            99,
            testing::NOW - 7200,
            Some(testing::NOW - 1),
        );
        assert_eq!(
            Evidence {
                responses: Vec::new(),
                lists: vec![stale_crl],
            }
            .status(&holder, &root, testing::NOW),
            RevocationStatus::Unknown
        );
    }
}
