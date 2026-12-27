package org.rupdf;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * PKCS#7 / CMS / PAdES digital signature verifier checking digest coverage, cryptographic
 * signatures, and certificate chains against caller-supplied trust anchors.
 */
public class PKCS7Verifier extends NativeHandle {
    public static final int PKCS7VerifierOK = 0;
    public static final int PKCS7VerifierDigestFailure = 1;
    public static final int PKCS7VerifierInvalidSignature = 2;
    public static final int PKCS7VerifierUntrustedCertificate = 3;
    public static final int PKCS7VerifierDisallowedChanges = 4;

    /** Verification result for one digital signature field. */
    public static final class SignatureReport {
        public final String fieldName;
        public final String subfilter;
        public final String signerName;
        public final String reason;
        public final String location;
        public final boolean digestMatches;
        public final boolean signatureValid;
        public final boolean cryptoValid;
        public final boolean chainTrusted;
        public final boolean intact;
        public final boolean isValid;
        public final boolean hasLaterChanges;
        public final List<String> disallowedChanges;
        public final List<String> warnings;

        public SignatureReport(
                String fieldName, String subfilter, String signerName, String reason,
                String location, boolean digestMatches, boolean signatureValid,
                boolean cryptoValid, boolean chainTrusted, boolean intact, boolean isValid,
                boolean hasLaterChanges, List<String> disallowedChanges, List<String> warnings) {
            this.fieldName = fieldName;
            this.subfilter = subfilter;
            this.signerName = signerName;
            this.reason = reason;
            this.location = location;
            this.digestMatches = digestMatches;
            this.signatureValid = signatureValid;
            this.cryptoValid = cryptoValid;
            this.chainTrusted = chainTrusted;
            this.intact = intact;
            this.isValid = isValid;
            this.hasLaterChanges = hasLaterChanges;
            this.disallowedChanges = disallowedChanges;
            this.warnings = warnings;
        }

        /**
         * Returns {@code true} ONLY when {@link #cryptoValid}, {@link #chainTrusted}, and
         * {@link #intact} are all {@code true}.
         */
        public boolean isValid() {
            return isValid;
        }

        public int statusCode() {
            if (!digestMatches) return PKCS7VerifierDigestFailure;
            if (!signatureValid) return PKCS7VerifierInvalidSignature;
            if (!intact) return PKCS7VerifierDisallowedChanges;
            if (!chainTrusted) return PKCS7VerifierUntrustedCertificate;
            return PKCS7VerifierOK;
        }
    }

    public PKCS7Verifier() {
        super(NativeBridge.pkcs7VerifierNew());
    }

    /** Adds a DER- or PEM-encoded trust-anchor root certificate. */
    public void addTrustedRoot(byte[] certificateBytes) {
        NativeBridge.pkcs7VerifierAddRoot(requireHandle(), certificateBytes);
    }

    /** Verifies every digital signature in {@code doc}. */
    public List<SignatureReport> verifyAll(PDFDocument doc) {
        return verifyField(doc, null);
    }

    /** Verifies a specific signature field (or all fields when {@code fieldName == null}). */
    public List<SignatureReport> verifyField(PDFDocument doc, String fieldName) {
        List<Object> raw = JsonMini.asArray(JsonMini.parse(
                NativeBridge.pkcs7VerifyJson(requireHandle(), doc.requireHandle(), fieldName)));
        List<SignatureReport> out = new ArrayList<>(raw.size());
        for (Object item : raw) {
            Map<String, Object> m = JsonMini.asObject(item);
            List<Object> rawWarn = JsonMini.asArray(m.get("warnings"));
            List<String> warnings = new ArrayList<>(rawWarn.size());
            for (Object w : rawWarn) {
                String s = JsonMini.asString(w);
                if (s != null) warnings.add(s);
            }
            List<Object> rawDisallowed = JsonMini.asArray(m.get("disallowed_changes"));
            List<String> disallowed = new ArrayList<>(rawDisallowed.size());
            for (Object d : rawDisallowed) {
                String s = JsonMini.asString(d);
                if (s != null) disallowed.add(s);
            }
            boolean digestOk = JsonMini.asBoolean(m.get("digest_matches"), false);
            boolean sigOk = JsonMini.asBoolean(m.get("signature_valid"), false);
            boolean cryptoOk = JsonMini.asBoolean(m.get("crypto_valid"), digestOk && sigOk);
            boolean trusted = JsonMini.asBoolean(m.get("chain_trusted"), false);
            boolean intact = JsonMini.asBoolean(m.get("intact"), false);
            boolean valid = JsonMini.asBoolean(m.get("is_valid"), cryptoOk && trusted && intact);
            boolean hasLater = JsonMini.asBoolean(m.get("has_later_changes"), false);
            out.add(new SignatureReport(
                    JsonMini.asStringOrEmpty(m.get("field_name")),
                    JsonMini.asStringOrEmpty(m.get("subfilter")),
                    JsonMini.asString(m.get("signer_name")),
                    JsonMini.asString(m.get("reason")),
                    JsonMini.asString(m.get("location")),
                    digestOk,
                    sigOk,
                    cryptoOk,
                    trusted,
                    intact,
                    valid,
                    hasLater,
                    disallowed,
                    warnings));
        }
        return out;
    }
}
