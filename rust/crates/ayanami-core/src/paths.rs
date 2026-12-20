//! Asset path conventions of the original engine (`backend/Paths.hx`,
//! `backend/Difficulty.hx`). Pure string helpers: no file system access here.

/// Normalizes a song name into its folder name. Port of `Paths.formatToSongPath`.
///
/// `"Dad Battle"` -> `"dad-battle"`, `"Don't Stop!"` -> `"dont-stop"`.
pub fn format_to_song_path(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| {
            if matches!(c, '~' | '&' | ';' | ':' | '<' | '>' | '#') || c.is_whitespace() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let hidden: String = replaced
        .chars()
        .filter(|c| !matches!(c, '.' | ',' | '\'' | '"' | '%' | '?' | '!'))
        .collect();
    hidden.trim().to_lowercase()
}

/// Difficulty names offered by default. Port of `Difficulty.defaultList`.
pub const DEFAULT_DIFFICULTIES: [&str; 3] = ["Easy", "Normal", "Hard"];

/// The difficulty whose chart has no file name postfix.
pub const DEFAULT_DIFFICULTY: &str = "Normal";

/// File name postfix of a difficulty chart: `""` for Normal, `"-hard"` for Hard.
pub fn difficulty_postfix(difficulty: &str) -> String {
    if format_to_song_path(difficulty) == format_to_song_path(DEFAULT_DIFFICULTY) {
        String::new()
    } else {
        format!("-{}", format_to_song_path(difficulty))
    }
}

/// Relative path of a chart: `data/bopeebo/bopeebo-hard.json`.
pub fn chart_path(song: &str, difficulty: &str) -> String {
    let folder = format_to_song_path(song);
    format!("data/{folder}/{folder}{}.json", difficulty_postfix(difficulty))
}

/// Relative path of a song's instrumental track (extension chosen by the caller).
pub fn inst_path(song: &str) -> String {
    format!("songs/{}/Inst", format_to_song_path(song))
}

/// Relative path of a voices track. `postfix` is e.g. `Some("Player")`.
pub fn voices_path(song: &str, postfix: Option<&str>) -> String {
    let mut path = format!("songs/{}/Voices", format_to_song_path(song));
    if let Some(p) = postfix {
        path.push('-');
        path.push_str(p);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn song_path_formatting() {
        assert_eq!(format_to_song_path("Dad Battle"), "dad-battle");
        assert_eq!(format_to_song_path("Don't Stop!"), "dont-stop");
        assert_eq!(format_to_song_path("Philly Nice"), "philly-nice");
        // Every whitespace character becomes a dash (the original does not trim dashes).
        assert_eq!(format_to_song_path(" Philly Nice "), "-philly-nice-");
        assert_eq!(format_to_song_path("Satin Panties"), "satin-panties");
    }

    #[test]
    fn chart_paths() {
        assert_eq!(chart_path("Bopeebo", "Normal"), "data/bopeebo/bopeebo.json");
        assert_eq!(chart_path("Bopeebo", "Hard"), "data/bopeebo/bopeebo-hard.json");
        assert_eq!(chart_path("Dad Battle", "Easy"), "data/dad-battle/dad-battle-easy.json");
        assert_eq!(voices_path("Bopeebo", Some("Player")), "songs/bopeebo/Voices-Player");
        assert_eq!(inst_path("Dad Battle"), "songs/dad-battle/Inst");
    }
}
