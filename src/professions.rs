//! The profession catalogue shown in the search dialog (`n`).
//!
//! Each profession knows how to find itself on every board:
//! - `categories`: the board's own category value, when the board has
//!   categories (precise, preferred);
//! - `search`: free-text phrases for boards without a matching category.
//!
//! Only list a board here if its category parameter really filters:
//! Remotive's public API ignores `category`, so it has no entries.
//!
//! Adding a source with categories? Add a `("<source id>", "<value>")` pair
//! to every profession it supports. Adding a profession? Append it to
//! `ALL` in its group. `cargo test` checks that every source id used here
//! exists and every profession id is unique.

#[derive(Debug)]
pub struct Profession {
    /// Used on the command line: `dragnet -p python`. Never rename.
    pub id: &'static str,
    pub name: &'static str,
    /// Heading in the search dialog.
    pub group: &'static str,
    /// Phrases for boards that have no category for this profession.
    pub search: &'static [&'static str],
    /// `(source id, that board's category value)`.
    pub categories: &'static [(&'static str, &'static str)],
}

impl Profession {
    pub fn category(&self, source: &str) -> Option<&'static str> {
        self.categories
            .iter()
            .find(|(s, _)| *s == source)
            .map(|(_, c)| *c)
    }
}

pub fn find(id: &str) -> Option<&'static Profession> {
    ALL.iter().find(|p| p.id == id)
}

const DEV: &str = "Development";
const MOBILE: &str = "Mobile & games";
const OPS: &str = "Infrastructure";
const QA: &str = "QA";
const DATA: &str = "Data & AI";
const MGMT: &str = "Product & management";
const DESIGN: &str = "Design";
const BIZ: &str = "Business";

macro_rules! p {
    ($id:literal, $name:literal, $group:expr, [$($s:literal),*], [$(($src:literal, $cat:literal)),*]) => {
        Profession { id: $id, name: $name, group: $group, search: &[$($s),*], categories: &[$(($src, $cat)),*] }
    };
}

#[rustfmt::skip]
pub static ALL: &[Profession] = &[
    // Development
    p!("python", "Python developer", DEV, ["python developer"], [("djinni", "Python"), ("dou", "Python")]),
    p!("javascript", "JavaScript / Frontend", DEV, ["frontend developer", "javascript developer"], [("djinni", "JavaScript"), ("dou", "Front End")]),
    p!("react", "React developer", DEV, ["react developer"], [("djinni", "React.js")]),
    p!("angular", "Angular developer", DEV, ["angular developer"], [("djinni", "Angular")]),
    p!("node", "Node.js developer", DEV, ["node.js developer"], [("djinni", "Node.js"), ("dou", "Node.js")]),
    p!("fullstack", "Full-stack developer", DEV, ["full stack developer", "fullstack"], [("djinni", "Fullstack")]),
    p!("java", "Java developer", DEV, ["java developer"], [("djinni", "Java"), ("dou", "Java")]),
    p!("dotnet", ".NET / C# developer", DEV, [".net developer", "c# developer"], [("djinni", ".NET"), ("dou", ".NET")]),
    p!("php", "PHP developer", DEV, ["php developer"], [("djinni", "PHP"), ("dou", "PHP")]),
    p!("golang", "Go developer", DEV, ["golang"], [("djinni", "Golang"), ("dou", "Golang")]),
    p!("rust", "Rust developer", DEV, ["rust developer"], [("djinni", "Rust"), ("dou", "Rust")]),
    p!("ruby", "Ruby developer", DEV, ["ruby developer", "rails"], [("djinni", "Ruby"), ("dou", "Ruby")]),
    p!("cpp", "C / C++ developer", DEV, ["c++ developer"], [("djinni", "C++"), ("dou", "C++")]),
    p!("scala", "Scala developer", DEV, ["scala developer"], [("djinni", "Scala"), ("dou", "Scala")]),
    p!("embedded", "Embedded engineer", DEV, ["embedded engineer", "firmware"], [("djinni", "Embedded"), ("dou", "Embedded")]),
    p!("architect", "Software architect", DEV, ["software architect", "solution architect"], [("djinni", "Architect"), ("dou", "Architect")]),
    // Mobile & games
    p!("ios", "iOS developer", MOBILE, ["ios developer", "swift developer"], [("djinni", "iOS"), ("dou", "iOS/macOS")]),
    p!("android", "Android developer", MOBILE, ["android developer", "kotlin developer"], [("djinni", "Android"), ("dou", "Android")]),
    p!("flutter", "Flutter developer", MOBILE, ["flutter developer"], [("djinni", "Flutter"), ("dou", "Flutter")]),
    p!("react-native", "React Native developer", MOBILE, ["react native"], [("djinni", "React Native"), ("dou", "React Native")]),
    p!("unity", "Game developer (Unity)", MOBILE, ["unity developer", "game developer"], [("djinni", "Unity"), ("dou", "Unity")]),
    // Infrastructure
    p!("devops", "DevOps / SRE", OPS, ["devops", "site reliability engineer"], [("djinni", "DevOps"), ("dou", "DevOps")]),
    p!("sysadmin", "System administrator", OPS, ["system administrator", "linux administrator"], [("djinni", "Sysadmin"), ("dou", "SysAdmin")]),
    p!("security", "Security engineer", OPS, ["security engineer"], [("djinni", "Security"), ("dou", "Security")]),
    p!("dba", "Database administrator", OPS, ["database administrator", "dba"], [("dou", "DBA")]),
    p!("support", "Support / helpdesk", OPS, ["technical support", "support engineer"], [("djinni", "Support"), ("dou", "Support")]),
    // QA
    p!("qa", "QA engineer (manual)", QA, ["qa engineer", "manual tester"], [("djinni", "QA"), ("dou", "QA")]),
    p!("qa-automation", "QA automation", QA, ["qa automation", "sdet"], [("djinni", "QA Automation"), ("dou", "QA")]),
    // Data & AI
    p!("ml", "AI / ML engineer", DATA, ["machine learning engineer", "ai engineer"], [("djinni", "ML AI"), ("dou", "AI/ML")]),
    p!("data-science", "Data scientist", DATA, ["data scientist"], [("djinni", "Data Science"), ("dou", "Data Science")]),
    p!("data-engineer", "Data engineer", DATA, ["data engineer"], [("djinni", "Data Engineer"), ("dou", "Data Engineer")]),
    p!("data-analyst", "Data / BI analyst", DATA, ["data analyst", "bi analyst"], [("djinni", "Data Analyst"), ("dou", "Analyst")]),
    // Product & management
    p!("product-manager", "Product manager", MGMT, ["product manager"], [("djinni", "Product Manager"), ("dou", "Product Manager")]),
    p!("project-manager", "Project manager", MGMT, ["project manager"], [("djinni", "Project Manager"), ("dou", "Project Manager")]),
    p!("business-analyst", "Business analyst", MGMT, ["business analyst"], [("djinni", "Business Analyst"), ("dou", "Analyst")]),
    p!("tech-writer", "Technical writer", MGMT, ["technical writer"], [("dou", "Technical Writer")]),
    // Design
    p!("design", "UI / UX designer", DESIGN, ["ui ux designer", "product designer"], [("djinni", "UI UX"), ("dou", "Design")]),
    // Business
    p!("marketing", "Marketing", BIZ, ["marketing manager"], [("djinni", "Marketing"), ("dou", "Marketing")]),
    p!("sales", "Sales", BIZ, ["sales manager"], [("djinni", "Sales"), ("dou", "Sales")]),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn ids_unique() {
        let mut seen = HashSet::new();
        for p in ALL {
            assert!(seen.insert(p.id), "duplicate profession id {}", p.id);
            assert!(
                !p.search.is_empty(),
                "{} needs at least one search phrase",
                p.id
            );
        }
    }

    #[test]
    fn categories_reference_real_sources() {
        let ids: HashSet<_> = crate::sources::all().iter().map(|s| s.info().id).collect();
        for p in ALL {
            for (src, _) in p.categories {
                assert!(ids.contains(src), "{}: unknown source {src:?}", p.id);
            }
        }
    }

    #[test]
    fn groups_are_contiguous() {
        let mut done = HashSet::new();
        let mut current = "";
        for p in ALL {
            if p.group != current {
                assert!(
                    done.insert(p.group),
                    "group {:?} is split; keep it together",
                    p.group
                );
                current = p.group;
            }
        }
    }
}
