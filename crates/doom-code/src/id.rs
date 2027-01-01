//! References to records: random UUIDs, version 4 (SPEC.md section 14.7).

/// The text of the id with these random bits, of which it uses 122.
pub fn random(mut bytes: [u8; 16]) -> String {
    let [.., version, _, variant, _, _, _, _, _, _, _] = &mut bytes;
    *version = *version & 0x0f | 0x40;
    *variant = *variant & 0x3f | 0x80;
    let hex = crate::hex(&bytes);
    let mut out = String::with_capacity(36);
    for (i, c) in hex.chars().enumerate() {
        if matches!(i, 8 | 12 | 16 | 20) {
            out.push('-');
        }
        out.push(c);
    }
    out
}

/// Whether the text has the form of a random UUID. Other versions hold the time or a name, so that
/// others can work them out. Nothing in the text says whether it was really made at random.
pub fn valid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            14 => b == b'4',
            19 => matches!(b, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => b.is_ascii_hexdigit(),
        })
}

/// Common names of things, for names of columns that are written as one word, such as `userid`.
const THINGS: [&str; 24] = [
    "user", "account", "customer", "member", "person", "owner", "order", "invoice", "payment", "item",
    "product", "note", "post", "message", "comment", "file", "document", "record", "row", "project", "task",
    "ticket", "group", "session",
];

/// Whether a column or field with this name refers to a record, such as `id`, `order_id`, `noteId`
/// or `rowid`. `paid` and `grid` do not.
pub fn names_record(name: &str) -> bool {
    let Some(word) = name.rsplit(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()) else {
        return false;
    };
    let lower = word.to_lowercase();
    let after = |end: &str| word.strip_suffix(end).is_some_and(|s| s.ends_with(|c: char| c.is_lowercase()));
    matches!(lower.as_str(), "id" | "uid" | "pk" | "oid")
        || after("Id")
        || after("ID")
        || lower.strip_suffix("id").is_some_and(|thing| THINGS.contains(&thing))
}

/// Whether a database could read the text as a number, so that it could be a counting reference.
pub fn counts(text: &str) -> bool {
    let text = text.trim();
    text.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) && text.parse::<f64>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_version_4() {
        assert_eq!(random([0; 16]), "00000000-0000-4000-8000-000000000000");
        assert_eq!(random([255; 16]), "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(random(*b"0123456789abcdef"), "30313233-3435-4637-b839-616263646566");
        for bytes in [[0; 16], [255; 16], *b"0123456789abcdef"] {
            assert!(valid(&random(bytes)));
        }
    }

    #[test]
    fn only_random_uuids_are_ids() {
        assert!(valid("9B2C1F0E-7D3A-4F56-A1B2-C3D4E5F60718"));
        for bad in [
            "",
            "17",
            "9b2c1f0e7d3a4f56a1b2c3d4e5f60718",
            "9b2c1f0e-7d3a-1f56-a1b2-c3d4e5f60718",
            "9b2c1f0e-7d3a-7f56-a1b2-c3d4e5f60718",
            "9b2c1f0e-7d3a-4f56-c1b2-c3d4e5f60718",
            "9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f6071",
            "9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f607188",
            "9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f6071g",
            "9b2c1f0e 7d3a-4f56-a1b2-c3d4e5f60718",
            // A digit in the place of each dash.
            "9b2c1f0ea7d3a-4f56-a1b2-c3d4e5f60718",
            "9b2c1f0ea7d3aa4f56aa1b2ac3d4e5f60718",
            "{9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f6071}",
            "9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f607é",
        ] {
            assert!(!valid(bad), "{bad}");
        }
    }

    #[test]
    fn names_of_references() {
        for yes in [
            "id",
            "ID",
            "Id",
            "order_id",
            "ORDER_ID",
            "orderId",
            "orderID",
            "rowid",
            "_rowid_",
            "oid",
            "uid",
            "user_pk",
            "userid",
            "UserId",
            "customer-id",
        ] {
            assert!(names_record(yes), "{yes}");
        }
        for no in [
            "", "_", "paid", "grid", "GRID", "valid", "bid", "void", "ids", "idea", "id_card", "year",
            "name", "uuid",
        ] {
            assert!(!names_record(no), "{no}");
        }
    }

    #[test]
    fn texts_a_database_reads_as_numbers() {
        for yes in ["1", " 17 ", "-3", "+3", "17.0", "1e3", ".5"] {
            assert!(counts(yes), "{yes}");
        }
        for no in [
            "",
            " ",
            "x",
            "1x",
            "inf",
            "nan",
            "NaN",
            "e",
            "-",
            "1-2",
            "0x1f",
            "9b2c1f0e-7d3a-4f56-a1b2-c3d4e5f60718",
        ] {
            assert!(!counts(no), "{no}");
        }
    }

    #[test]
    fn a_word_that_ends_in_id_can_be_any_thing() {
        assert!(names_record("hotelId") && names_record("hotelID") && names_record("my_hotelId"));
        assert!(!names_record("hotelid") && !names_record("HOTELID") && !names_record("Id2"));
    }
}
