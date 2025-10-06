use core::fmt::Display;

use chrono::{DateTime, FixedOffset};

#[derive(Debug)]
pub struct TimestampedLogLine<'a> {
    pub time: Timestamp<'a>, // lazily parsed
    pub line: LogLine<'a>,
}

#[derive(Debug)]
pub enum LogLine<'a> {
    PacmanInvocation(&'a str),
    AlpmScriptlet(&'a str),
    TransactionStarted,
    TransactionCompleted,
    Installed {
        name: PackageName<'a>,
        version: Version<'a>,
    },
    Reinstalled {
        name: PackageName<'a>,
        version: Version<'a>,
    },
    Removed {
        name: PackageName<'a>,
        version: Version<'a>,
    },
    Upgraded {
        name: PackageName<'a>,
        from: Version<'a>,
        to: Version<'a>,
    },
    Downgraded {
        name: PackageName<'a>,
        from: Version<'a>,
        to: Version<'a>,
    },
    Other {
        component: &'a str,
        line: &'a str,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Timestamp<'a>(pub &'a str);

impl Timestamp<'_> {
    pub fn parse(&self) -> DateTime<FixedOffset> {
        chrono::DateTime::parse_from_str(self.0, "%Y-%m-%dT%H:%M:%S%z")
            .expect("Failed to parse timestamp")
    }
}

// impl<Z: TimeZone> PartialEq<Timestamp<'_>> for chrono::DateTime<Z> {
//     fn eq(&self, other: &Timestamp<'_>) -> bool {
//         self == &other.parse()
//     }
// }

// impl<Z: TimeZone> PartialOrd<Timestamp<'_>> for chrono::DateTime<Z> {
//     fn partial_cmp(&self, other: &Timestamp<'_>) -> Option<std::cmp::Ordering> {
//         self.partial_cmp(&other.parse())
//     }
// }

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageName<'a>(pub &'a str);

impl Display for PackageName<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Version<'a>(pub &'a str);

impl Display for Version<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug)]
pub struct Invocation<'a> {
    pub start: DateTime<FixedOffset>,
    pub command: &'a str,
    pub lines: Vec<TimestampedLogLine<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct Transaction<'a> {
    pub start: Timestamp<'a>,
    pub end: Timestamp<'a>,
    pub lines: &'a [TimestampedLogLine<'a>],
}

#[derive(Debug)]
pub struct TransactionSummary {
    pub installed: usize,
    pub reinstalled: usize,
    pub removed: usize,
    pub upgraded: usize,
    pub downgraded: usize,
}

impl<'a> TimestampedLogLine<'a> {
    pub fn from_str(s: &'a str) -> Result<Self, nom::Err<nom::error::Error<&'a str>>> {
        use nom::{Parser as _, branch::*, bytes::complete::*, combinator::*, sequence::*};

        let (rest, (time, module)) = (
            map(delimited(tag("["), take_until("]"), tag("] ")), Timestamp),
            delimited(tag("["), take_until("]"), tag("] ")),
        )
            .parse(s)?;

        if module == "ALPM-SCRIPTLET" {
            return Ok(TimestampedLogLine {
                time,
                line: LogLine::AlpmScriptlet(rest),
            });
        }

        fn package_name(s: &str) -> nom::IResult<&str, PackageName> {
            map(take_while1(|c: char| c.is_alphanumeric() || "@._+-".contains(c)), PackageName)
                .parse(s)
        }

        fn version(s: &str) -> nom::IResult<&str, Version> {
            map(take_while1(|c: char| c.is_alphanumeric() || "@._+-:~".contains(c)), Version)
                .parse(s)
        }

        let (rest, line) = alt((
            map(delimited(tag("Running '"), take_until("'"), tag("'")), LogLine::PacmanInvocation),
            map(tag("transaction started"), |_| LogLine::TransactionStarted),
            map(tag("transaction completed"), |_| LogLine::TransactionCompleted),
            map(
                (tag("installed "), package_name, delimited(tag(" ("), version, tag(")"))),
                |(_, name, version)| LogLine::Installed { name, version },
            ),
            map(
                (tag("reinstalled "), package_name, delimited(tag(" ("), version, tag(")"))),
                |(_, name, version)| LogLine::Reinstalled { name, version },
            ),
            map(
                (tag("removed "), package_name, delimited(tag(" ("), version, tag(")"))),
                |(_, name, version)| LogLine::Removed { name, version },
            ),
            map(
                (
                    tag("upgraded "),
                    package_name,
                    delimited(tag(" ("), separated_pair(version, tag(" -> "), version), tag(")")),
                ),
                |(_, name, (from, to))| LogLine::Upgraded { name, from, to },
            ),
            map(
                (
                    tag("downgraded "),
                    package_name,
                    delimited(tag(" ("), separated_pair(version, tag(" -> "), version), tag(")")),
                ),
                |(_, name, (from, to))| LogLine::Downgraded { name, from, to },
            ),
            map(take_while(|_| true), |line| LogLine::Other { component: module, line }),
        ))
        .parse(rest)?;

        if rest != "" {
            return Err(nom::Err::Error(nom::error::Error::new(rest, nom::error::ErrorKind::Eof)));
        }

        Ok(TimestampedLogLine { time, line })
    }
}

impl Invocation<'_> {
    /// # Example
    ///
    /// ```
    /// let path = "/var/log/pacman.log";
    ///
    /// let file = File::open(path).expect("Failed to open pacman.log");
    /// let map = unsafe { memmap2::Mmap::map(&file) }.expect("Failed to mmap pacman.log");
    ///
    /// let invocations = Invocation::read_from(&map)?;
    /// ```
    pub fn read_from(log: &[u8]) -> Result<Vec<Invocation>, String> {
        let mut invocations = vec![];
        let mut current_invocation = None;

        for (idx, line) in log.split(|&b| b == b'\n').enumerate() {
            if line.is_empty() {
                continue;
            }

            let line = std::str::from_utf8(line)
                .map_err(|e| format!("Invalid UTF-8 in line {}: {:?}", idx + 1, e))?;

            let line = TimestampedLogLine::from_str(line)
                .map_err(|e| format!("Failed to parse line {}: {:?}", idx + 1, e))?;

            match line.line {
                LogLine::PacmanInvocation(cmd) => {
                    if let Some(inv) = current_invocation.take() {
                        invocations.push(inv);
                    }

                    current_invocation = Some(Invocation {
                        start: line.time.parse(),
                        command: cmd,
                        lines: vec![],
                    });
                }
                _ => {
                    if let Some(inv) = current_invocation.as_mut() {
                        inv.lines.push(line);
                    }
                }
            }
        }

        if let Some(inv) = current_invocation.take() {
            invocations.push(inv);
        }

        Ok(invocations)
    }

    fn transactions(&self) -> Vec<Transaction> {
        let mut transactions = vec![];
        let mut start_idx = None;

        for (idx, line) in self.lines.iter().enumerate() {
            match line.line {
                LogLine::TransactionStarted => {
                    if start_idx.is_none() {
                        start_idx = Some(idx);
                    }
                }
                LogLine::TransactionCompleted => {
                    if let Some(start) = start_idx.take() {
                        transactions.push(Transaction {
                            start: self.lines[start].time,
                            end: line.time,
                            lines: &self.lines[start..=idx],
                        });
                    }
                }
                _ => {}
            }
        }

        transactions
    }

    // isn't there always just one though?
    pub fn transaction(&self) -> Option<Transaction> {
        let transactions = self.transactions();
        if transactions.len() == 1 {
            Some(transactions[0])
        } else if transactions.len() > 1 {
            panic!("Multiple transactions found in a single invocation");
        } else {
            None
        }
    }
}

impl Transaction<'_> {
    pub fn summary(&self) -> TransactionSummary {
        let mut summary = TransactionSummary {
            installed: 0,
            reinstalled: 0,
            removed: 0,
            upgraded: 0,
            downgraded: 0,
        };

        for line in self.lines {
            match line.line {
                LogLine::Installed { .. } => summary.installed += 1,
                LogLine::Reinstalled { .. } => summary.reinstalled += 1,
                LogLine::Removed { .. } => summary.removed += 1,
                LogLine::Upgraded { .. } => summary.upgraded += 1,
                LogLine::Downgraded { .. } => summary.downgraded += 1,
                _ => {}
            }
        }

        summary
    }
}

impl Display for Invocation<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {}",
            self.start,
            self.transaction()
                .map(|t| t.summary().to_string())
                .unwrap_or_else(|| "no transaction".to_string())
        )
    }
}

impl Display for TransactionSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        [self.installed, self.reinstalled, self.removed, self.upgraded, self.downgraded]
            .iter()
            .zip(["installed", "reinstalled", "removed", "upgraded", "downgraded"])
            .filter(|(count, _)| **count > 0)
            .enumerate()
            .try_for_each(|(i, (count, label))| {
                if i > 0 {
                    write!(f, ", ")?;
                }
                write!(f, "{} {}", count, label)
            })
    }
}
