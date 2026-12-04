//! pytest-xdist worker count (`-n`).

use std::fmt;

/// How many xdist workers to run tests in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Workers {
    /// `-n auto`: one worker per CPU core.
    #[default]
    Auto,
    /// No workers: tests run in the pytest process; no `-n` is passed.
    Off,
    /// `-n N`.
    Count(u32),
}

impl Workers {
    /// Parses the stored form (`auto`, `0`, `4`).
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "auto" => Some(Self::Auto),
            "0" | "off" => Some(Self::Off),
            n => n.parse().ok().filter(|&n| n > 0).map(Self::Count),
        }
    }

    /// The value for `-n`, also the stored form.
    pub fn arg(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Off => "0".into(),
            Self::Count(n) => n.to_string(),
        }
    }

    /// pytest arguments selecting this worker count; none when off.
    pub fn args(self) -> Vec<String> {
        match self {
            Self::Off => Vec::new(),
            _ => vec!["-n".into(), self.arg()],
        }
    }

    /// Choices offered to the user for a machine with `cpus` cores. `current`
    /// is included even if it is larger (e.g. a session from another machine).
    pub fn choices(cpus: usize, current: Self) -> Vec<Self> {
        let cpus = cpus.max(1) as u32;
        let mut counts: Vec<u32> = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64]
            .into_iter()
            .filter(|&n| n <= cpus)
            .chain([cpus])
            .collect();
        if let Self::Count(n) = current {
            counts.push(n);
        }
        counts.sort_unstable();
        counts.dedup();
        [Self::Auto, Self::Off]
            .into_iter()
            .chain(counts.into_iter().map(Self::Count))
            .collect()
    }
}

impl fmt::Display for Workers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Auto => f.write_str("auto"),
            Self::Off => f.write_str("off"),
            Self::Count(n) => write!(f, "{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_arg_round_trip() {
        for w in [Workers::Auto, Workers::Off, Workers::Count(4)] {
            assert_eq!(Workers::parse(&w.arg()), Some(w));
        }
        assert_eq!(Workers::parse("off"), Some(Workers::Off));
        assert_eq!(Workers::parse("-2"), None);
        assert_eq!(Workers::parse("x"), None);
        assert_eq!(Workers::Auto.args(), ["-n", "auto"]);
        assert_eq!(Workers::Count(4).args(), ["-n", "4"]);
        assert!(Workers::Off.args().is_empty());
    }

    #[test]
    fn choices_up_to_cpu_count() {
        let c = Workers::choices(6, Workers::Auto);
        assert_eq!(
            c,
            [
                Workers::Auto,
                Workers::Off,
                Workers::Count(1),
                Workers::Count(2),
                Workers::Count(3),
                Workers::Count(4),
                Workers::Count(6),
            ]
        );
        assert!(Workers::choices(4, Workers::Count(32)).contains(&Workers::Count(32)));
    }
}
