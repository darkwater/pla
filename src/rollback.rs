use std::collections::BTreeSet;
use std::{collections::HashMap, path::PathBuf};
use std::{fmt::Display, io};

use crate::log::{Invocation, LogLine, PackageName, Version};

pub struct PackageSet<'a> {
    packages: HashMap<PackageName<'a>, (Action, Version<'a>)>,
    remove: Vec<PackageName<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Remove,
    Upgrade,
    Downgrade,
}

impl Display for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::Install => "install",
            Action::Remove => "remove",
            Action::Upgrade => "upgrade",
            Action::Downgrade => "downgrade",
        }
        .fmt(f)
    }
}

impl<'a> PackageSet<'a> {
    pub fn reverse_invocations(iter: &'a [Invocation]) -> Self {
        let mut set = PackageSet {
            packages: HashMap::new(),
            remove: Vec::new(),
        };

        for action in iter
            .iter()
            .rev()
            .flat_map(|i| i.transaction())
            .flat_map(|t| t.lines)
            .map(|l| &l.line)
        {
            set.reverse_apply(action);
        }

        set
    }

    pub fn reverse_apply(&mut self, action: &LogLine<'a>) {
        match action {
            LogLine::Installed { name, .. } => {
                self.packages.remove(&name);
                self.remove.push(*name);
            }
            LogLine::Reinstalled { .. } => {}
            LogLine::Removed { name, version } => {
                self.packages.insert(*name, (Action::Install, *version));
                self.remove.retain(|n| n != name);
            }
            LogLine::Upgraded { name, from, .. } => {
                self.packages.insert(*name, (Action::Downgrade, *from));
            }
            LogLine::Downgraded { name, from, .. } => {
                self.packages.insert(*name, (Action::Upgrade, *from));
            }
            _ => {}
        }
    }

    pub fn actions(
        &self,
    ) -> impl Iterator<Item = (Action, PackageName<'a>, Option<Version<'a>>)> + '_ {
        self.packages
            .iter()
            .map(|(name, (action, version))| (*action, *name, Some(*version)))
            .chain(self.remove.iter().map(|name| (Action::Remove, *name, None)))
    }

    pub fn packages_to_remove(&self) -> &[PackageName<'a>] {
        &self.remove
    }

    pub fn package_files_to_install(
        &self,
        cache_dir: PathBuf,
    ) -> io::Result<Vec<(PackageName, io::Result<PathBuf>)>> {
        let files: BTreeSet<String> = std::fs::read_dir(&cache_dir)?
            .map(|e| io::Result::Ok(e?.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<BTreeSet<String>>>()?;

        Ok(self
            .packages
            .iter()
            .map(|(name, (_, version))| {
                let archs = ["x86_64", "any"];

                let filename = archs
                    .iter()
                    .map(|arch| format!("{name}-{version}-{arch}.pkg.tar.zst"))
                    .find(|file| files.contains(file))
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            format!("Package file for {name} {version} not found in cache"),
                        )
                    })
                    .map(|name| PathBuf::from(cache_dir.join(name)));

                (*name, filename)
            })
            .collect())
    }
}

impl Display for PackageSet<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut actions: Vec<_> = self.actions().collect();
        actions.sort_by_key(|(_, name, _)| *name);

        for (action, name, version) in actions {
            match version {
                Some(version) => writeln!(f, "{action:<9} {name:<25} to {version}")?,
                None => writeln!(f, "{action:<9} {name}")?,
            }
        }
        Ok(())
    }
}
