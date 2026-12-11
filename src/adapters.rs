#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub number: u32,
    pub name: String,
    pub description: Option<String>,
}

impl Adapter {
    pub fn label(&self) -> String {
        match &self.description {
            Some(description) => format!("{}: {} — {}", self.number, description, self.name),
            None => format!("{}: {}", self.number, self.name),
        }
    }
}

// Only the discovery output from `-h` is parsed. Flash logs are never parsed.
pub fn parse_adapters(help: &str) -> Vec<Adapter> {
    let mut adapters: Vec<Adapter> = Vec::new();
    for line in help.lines() {
        let line = line.trim();
        if let Some(description) = line
            .strip_prefix("(Description: ")
            .and_then(|s| s.strip_suffix(')'))
        {
            if let Some(adapter) = adapters.last_mut() {
                adapter.description = Some(description.to_owned());
            }
            continue;
        }
        let Some((number, name)) = line.split_once(':') else {
            continue;
        };
        let Ok(number) = number.parse::<u32>() else {
            continue;
        };
        let name = name.trim();
        if number > 0 && !name.is_empty() {
            adapters.push(Adapter {
                number,
                name: name.to_owned(),
                description: None,
            });
        }
    }
    adapters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_linux_and_windows_names_without_treating_help_as_an_adapter() {
        let result = parse_adapters(
            "Usage:\nap51-flash [-m <MAC>] interface image\n\n1: enp3s0\n\t(No description available)\n\n3: \\Device\\NPF_{123-456}\n\t(Description: USB Ethernet Adapter)\n",
        );
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].name, "enp3s0");
        assert_eq!(result[0].description, None);
        assert_eq!(result[1].number, 3);
        assert_eq!(result[1].name, "\\Device\\NPF_{123-456}");
        assert_eq!(
            result[1].description.as_deref(),
            Some("USB Ethernet Adapter")
        );
    }
}
