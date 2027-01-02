use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn path() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("速記筆").join("專有名詞.txt"))
        .ok_or("找不到本機應用程式資料夾。".into())
}

#[derive(Default)]
pub struct Glossary {
    entries: HashMap<char, Vec<(String, String)>>,
    pub count: usize,
}

impl Glossary {
    pub fn read(path: &Path) -> Result<(Self, String), String> {
        let mut data = Vec::new();
        fs::File::open(path)
            .and_then(|f| f.take(1_048_577).read_to_end(&mut data))
            .map_err(|e| format!("無法讀取詞庫。{e}"))?;
        if data.len() > 1_048_576 {
            return Err("詞庫須小於或等於 1 MB。".into());
        }
        let text = String::from_utf8(data).map_err(|_| "請將詞庫另存為 UTF-8 文字檔。")?;
        Ok((Self::parse(&text)?, text))
    }
    pub fn local() -> Result<Self, String> {
        let file = path()?;
        if !file.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self::default());
        }
        Self::read(&file).map(|(g, _)| g)
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut dict = Self::default();
        let mut known = HashMap::new();
        let mut names = HashSet::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<_> = line.split([',', '，', '\t']).map(str::trim).collect();
            let name = fields[0];
            for word in fields {
                if word.chars().count() > 80
                    || word.chars().any(|c| c.is_control() || c == '"')
                    || !word.chars().any(char::is_alphanumeric)
                {
                    return Err(format!(
                        "第 {} 行格式錯誤。每欄限 1 到 80 字，請移除空欄、引號或控制字元。",
                        i + 1
                    ));
                }
                let key = word.to_ascii_lowercase();
                if let Some(prev) = known.insert(key.clone(), name) {
                    if prev != name {
                        return Err(format!("第 {} 行有詞彙對應到不同名稱，請先修正。", i + 1));
                    }
                    continue;
                }
                if known.len() > 10000 {
                    return Err("正名與別名合計最多 10,000 個。".into());
                }
                dict.entries
                    .entry(key.chars().next().unwrap())
                    .or_default()
                    .push((key, name.to_owned()));
            }
            names.insert(name);
        }
        if names.is_empty() {
            return Err("詞庫是空的，請每行填入一個專有名詞。".into());
        }
        dict.count = names.len();
        for group in dict.entries.values_mut() {
            group.sort_by_key(|(word, _)| std::cmp::Reverse(word.len()));
        }
        Ok(dict)
    }
    // Longest exact match, once per input span. Don't expand AI inside 'mail'.
    pub fn apply(&self, text: &str) -> (String, usize) {
        if self.entries.is_empty() {
            return (text.to_owned(), 0);
        }
        let mut out = String::new();
        let mut hits = HashSet::new();
        let mut rest = text;
        let ascii = |c: char| c.is_ascii_alphanumeric() || c == '_';
        while let Some(c) = rest.chars().next() {
            let before = &text[..text.len() - rest.len()];
            let matched = self.entries.get(&c.to_ascii_lowercase()).and_then(|group| {
                group.iter().find(|(word, _)| {
                    rest.get(..word.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(word))
                        && !(ascii(c) && before.ends_with(ascii))
                        && !(word.ends_with(ascii) && rest[word.len()..].starts_with(ascii))
                })
            });
            if let Some((word, name)) = matched {
                out.push_str(name);
                hits.insert(name);
                rest = &rest[word.len()..];
            } else {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        (out, hits.len())
    }
}

#[allow(dead_code)]
pub fn save(file: &Path, text: &str) -> Result<(), String> {
    Glossary::parse(text)?;
    fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let written = out.write_all(text.as_bytes()).and_then(|_| out.sync_all());
    drop(out);
    written.and_then(|_| fs::rename(&tmp, file)).map_err(|e| {
        let _ = fs::remove_file(tmp);
        format!("無法儲存詞庫。{e}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precise_terms() {
        let g = Glossary::parse("\u{feff}# 詞庫\r\nAI,愛哀\n晶圓\t金元\n晶圓廠,金元廠\n").unwrap();
        assert_eq!(g.count, 3);
        assert_eq!(
            g.apply("mail AI2 金元廠做ai，愛哀。"),
            ("mail AI2 晶圓廠做AI，AI。".into(), 2)
        );
        for invalid in ["", "#註解", "甲,乙\n丙,乙", "甲,,丙", "甲,乙\n乙"] {
            assert!(Glossary::parse(invalid).is_err());
        }
    }
    #[test]
    fn invalid_import_preserves_old_list() {
        let file = std::env::temp_dir().join(format!("sujibi-terms-{}.txt", std::process::id()));
        save(&file, "晶圓").unwrap();
        save(&file, "晶圓廠").unwrap();
        assert!(save(&file, "").is_err());
        assert_eq!(Glossary::read(&file).unwrap().1, "晶圓廠");
        fs::remove_file(file).unwrap();
    }
}
