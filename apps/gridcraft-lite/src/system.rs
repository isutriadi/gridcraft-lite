//! The region of the computer: Ruztpi's `region.conf` when there is one, else the locale.
use std::path::PathBuf;

use gridcraft_core::Region;
use gridcraft_core::region;

/// The locale the desktop runs in.
fn locale() -> String {
    let var = |name: &&str| std::env::var(name).ok().filter(|v| !v.is_empty());
    ["LC_ALL", "LC_NUMERIC", "LANG"].iter().find_map(var).filter(|l| !matches!(l.as_str(), "C" | "POSIX" | "C.UTF-8")).unwrap_or_else(|| "id".into())
}

/// `$XDG_CONFIG_HOME/ruztpi/region.conf`, with `~/.config` as its default.
fn file() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    Some(var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?.join("ruztpi/region.conf"))
}

/// The region `conf`, lines of `key = value`, asks for. `fallback` is the locale, for a file
/// without a region.
fn read(conf: &str, fallback: &str) -> Region {
    let get = |key: &str| conf.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim());
    let found = *region::lookup(get("region").filter(|v| !v.is_empty()).unwrap_or(fallback));
    let mark = |v: &str| match v {
        "comma" => Some(','),
        "dot" => Some('.'),
        "space" => Some(' '),
        _ => None,
    };
    let (decimal, group) = (get("decimal").and_then(mark), get("group").and_then(mark));
    if decimal.is_none() && group.is_none() {
        return found;
    }
    let decimal = decimal.unwrap_or(found.decimal);
    found.with_number_symbols(decimal, group.or(Some(found.group)))
}

/// Read once at the start: the engine keeps the region for as long as it runs.
pub(crate) fn region() -> &'static Region {
    static REGION: std::sync::OnceLock<Region> = std::sync::OnceLock::new();
    REGION.get_or_init(|| read(&file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default(), &locale()))
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn the_file_wins_over_the_locale_and_its_marks_over_the_region() {
        assert_eq!(read("", "id_ID.UTF-8").tag, "id-ID");
        let r = read("region = en-US\ndecimal = comma\ngroup = space\n", "id_ID.UTF-8");
        assert_eq!((r.tag, r.decimal, r.group), ("en-US", ',', ' '));
        assert_eq!(read("region =\nnot a line", "de_DE").tag, "de-DE");
    }
}
