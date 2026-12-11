use std::{fs::File, path::Path};

pub fn normalize_mac(input: &str) -> Result<String, &'static str> {
    let input = input.trim();
    let parts: Vec<_> = input.split(':').collect();
    if parts.len() != 6
        || parts
            .iter()
            .any(|part| part.len() != 2 || !part.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err("MAC im Format AA:BB:CC:DD:EE:FF eingeben.");
    }
    let first = u8::from_str_radix(parts[0], 16).expect("validated hexadecimal octet");
    if first & 1 != 0 || parts.iter().all(|part| *part == "00") {
        return Err(
            "Bitte eine Unicast-Geräteadresse eingeben (keine Null-, Broadcast- oder Multicast-Adresse).",
        );
    }
    Ok(input.to_ascii_uppercase())
}

pub fn validate_image(path: &Path) -> Result<(), String> {
    let file = File::open(path).map_err(|error| format!("Image nicht lesbar: {error}"))?;
    let metadata = file
        .metadata()
        .map_err(|error| format!("Image nicht prüfbar: {error}"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("Bitte eine vorhandene, nicht leere Image-Datei auswählen.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_normalizes_target_mac() {
        assert_eq!(
            normalize_mac(" 02:ab:cd:ef:12:34 "),
            Ok("02:AB:CD:EF:12:34".into())
        );
        for invalid in [
            "",
            "aa-bb-cc-dd-ee-ff",
            "a:bb:cc:dd:ee:ff",
            "00:11:22:33:44:gg",
            "00:00:00:00:00:00",
            "FF:FF:FF:FF:FF:FF",
            "01:00:5e:00:00:01",
        ] {
            assert!(normalize_mac(invalid).is_err(), "{invalid}");
        }
    }
}
