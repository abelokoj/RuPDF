//! Roles of tagged content.

/// Defines [`StructureRole`] with its PDF names.
macro_rules! structure_roles {
    ($($variant:ident = $name:literal,)+) => {
        /// A standard structure type of PDF 1.7 or 2.0.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum StructureRole {
            $(
                #[doc = concat!("`", $name, "` in PDF.")]
                $variant,
            )+
        }

        impl StructureRole {
            /// Every role, in the order of the standard.
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            /// Returns the PDF name of this role.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            /// Finds a role by its PDF name.
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

structure_roles! {
    Document = "Document",
    DocumentFragment = "DocumentFragment",
    Part = "Part",
    Art = "Art",
    Sect = "Sect",
    Div = "Div",
    BlockQuote = "BlockQuote",
    Caption = "Caption",
    Toc = "TOC",
    TocItem = "TOCI",
    Index = "Index",
    NonStruct = "NonStruct",
    Private = "Private",
    Aside = "Aside",
    Title = "Title",
    FeNote = "FENote",
    Sub = "Sub",
    Paragraph = "P",
    Heading = "H",
    H1 = "H1",
    H2 = "H2",
    H3 = "H3",
    H4 = "H4",
    H5 = "H5",
    H6 = "H6",
    List = "L",
    ListItem = "LI",
    Label = "Lbl",
    ListBody = "LBody",
    Table = "Table",
    TableRow = "TR",
    TableHeader = "TH",
    TableData = "TD",
    TableHead = "THead",
    TableBody = "TBody",
    TableFoot = "TFoot",
    Span = "Span",
    Quote = "Quote",
    Note = "Note",
    Reference = "Reference",
    BibEntry = "BibEntry",
    Code = "Code",
    Link = "Link",
    Annot = "Annot",
    Em = "Em",
    Strong = "Strong",
    Ruby = "Ruby",
    RubyBase = "RB",
    RubyText = "RT",
    RubyPunctuation = "RP",
    Warichu = "Warichu",
    WarichuText = "WT",
    WarichuPunctuation = "WP",
    Figure = "Figure",
    Formula = "Formula",
    Form = "Form",
    Artifact = "Artifact",
}

/// Scope of a table header cell (`TH`) for accessibility (ISO 32000-2, Table 384).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableScope {
    /// Header applies to cells in the same row.
    Row,
    /// Header applies to cells in the same column.
    Column,
    /// Header applies to both its row and its column.
    Both,
}

impl TableScope {
    /// Returns the PDF name for `/Scope`.
    #[must_use]
    pub const fn pdf_name(self) -> &'static str {
        match self {
            Self::Row => "Row",
            Self::Column => "Column",
            Self::Both => "Both",
        }
    }
}

/// List numbering style (`/ListNumbering` in `/O /List` attribute dictionary, ISO 32000-2 Table 381).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ListNumbering {
    /// No automatic numbering (`None`).
    None,
    /// Solid circular bullet (`Disc`).
    Disc,
    /// Open circular bullet (`Circle`).
    Circle,
    /// Solid square bullet (`Square`).
    Square,
    /// Decimal Arabic numerals (`Decimal`).
    Decimal,
    /// Uppercase Roman numerals (`UpperRoman`).
    UpperRoman,
    /// Lowercase Roman numerals (`LowerRoman`).
    LowerRoman,
    /// Uppercase Latin letters (`UpperAlpha`).
    UpperAlpha,
    /// Lowercase Latin letters (`LowerAlpha`).
    LowerAlpha,
}

impl ListNumbering {
    /// Returns the PDF name for `/ListNumbering`.
    #[must_use]
    pub const fn pdf_name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Disc => "Disc",
            Self::Circle => "Circle",
            Self::Square => "Square",
            Self::Decimal => "Decimal",
            Self::UpperRoman => "UpperRoman",
            Self::LowerRoman => "LowerRoman",
            Self::UpperAlpha => "UpperAlpha",
            Self::LowerAlpha => "LowerAlpha",
        }
    }
}

/// Optional semantic, table, list, formula, and artifact attributes attached to a structure element.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct StructureAttributes {
    /// Alternate description for non-textual content (`/Alt`).
    pub alt: Option<String>,
    /// Replacement text (`/ActualText`).
    pub actual_text: Option<String>,
    /// Expanded form of an abbreviation (`/E`).
    pub expansion: Option<String>,
    /// Title of the structure element (`/T`).
    pub title: Option<String>,
    /// BCP 47 language tag overriding the document language (`/Lang`).
    pub language: Option<String>,
    /// Element identifier (`/ID`), useful for table `Headers` references.
    pub id: Option<String>,
    /// Table header scope (`/Scope` in `/O /Table` attribute dictionary).
    pub table_scope: Option<TableScope>,
    /// Number of rows spanned by a `TH` or `TD` cell (when > 1).
    pub row_span: Option<u32>,
    /// Number of columns spanned by a `TH` or `TD` cell (when > 1).
    pub col_span: Option<u32>,
    /// IDs of `TH` header cells associated with a `TD` cell (`/Headers`).
    pub headers: Vec<String>,
    /// Optional summary of a `Table` element (`/Summary`).
    pub table_summary: Option<String>,
    /// List numbering style (`/ListNumbering` in `/O /List` attribute dictionary).
    pub list_numbering: Option<ListNumbering>,
    /// Raw `MathML` XML associated with a `Formula` element (`/AF` in PDF 2.0 / PDF/UA-2).
    pub math_ml: Option<String>,
    /// Marks decorative content as a PDF `/Artifact` rather than a structure element.
    pub is_artifact: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for role in StructureRole::ALL {
            assert_eq!(StructureRole::from_name(role.name()), Some(*role));
        }
        assert_eq!(StructureRole::from_name("Chapter"), None);
    }

    #[test]
    fn table_scope_and_list_numbering_pdf_names() {
        assert_eq!(TableScope::Row.pdf_name(), "Row");
        assert_eq!(TableScope::Column.pdf_name(), "Column");
        assert_eq!(TableScope::Both.pdf_name(), "Both");
        assert_eq!(ListNumbering::None.pdf_name(), "None");
        assert_eq!(ListNumbering::Disc.pdf_name(), "Disc");
        assert_eq!(ListNumbering::Circle.pdf_name(), "Circle");
        assert_eq!(ListNumbering::Square.pdf_name(), "Square");
        assert_eq!(ListNumbering::Decimal.pdf_name(), "Decimal");
        assert_eq!(ListNumbering::UpperRoman.pdf_name(), "UpperRoman");
        assert_eq!(ListNumbering::LowerRoman.pdf_name(), "LowerRoman");
        assert_eq!(ListNumbering::UpperAlpha.pdf_name(), "UpperAlpha");
        assert_eq!(ListNumbering::LowerAlpha.pdf_name(), "LowerAlpha");
        assert!(!StructureAttributes::default().is_artifact);
    }
}
