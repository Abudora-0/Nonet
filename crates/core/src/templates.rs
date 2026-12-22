//! Ready-made file types for Create. Most start with a few useful lines, and the Office ones are
//! small valid documents, because Excel refuses an empty file.

pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    /// Default file name with its extension.
    pub file: &'static str,
}

pub const TEMPLATES: [Template; 14] = [
    Template { id: "word", name: "Word document", file: "New document.docx" },
    Template { id: "excel", name: "Excel workbook", file: "New workbook.xlsx" },
    Template { id: "rtf", name: "Rich text", file: "New document.rtf" },
    Template { id: "csv", name: "CSV table", file: "data.csv" },
    Template { id: "python", name: "Python script", file: "main.py" },
    Template { id: "html", name: "Web page", file: "index.html" },
    Template { id: "css", name: "CSS file", file: "style.css" },
    Template { id: "js", name: "JavaScript", file: "script.js" },
    Template { id: "json", name: "JSON file", file: "data.json" },
    Template { id: "c", name: "C program", file: "main.c" },
    Template { id: "cpp", name: "C++ program", file: "main.cpp" },
    Template { id: "java", name: "Java class", file: "Main.java" },
    Template { id: "sql", name: "SQL script", file: "query.sql" },
    Template { id: "bat", name: "Batch file", file: "run.bat" },
];

/// Marks a `CreateItem::template` that names one of the templates above and not a file.
pub const PREFIX: &str = "builtin:";

pub fn find(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

/// What a new file starts with.
pub fn contents(id: &str) -> Vec<u8> {
    match id {
        "word" => docx(),
        "excel" => xlsx(),
        "rtf" => b"{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0 Segoe UI;}}\\f0\\fs22\\par}".to_vec(),
        "python" => b"def main():\n    print(\"Hello\")\n\n\nif __name__ == \"__main__\":\n    main()\n".to_vec(),
        "html" => b"<!doctype html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>New page</title>\n</head>\n<body>\n\n</body>\n</html>\n".to_vec(),
        "json" => b"{\n}\n".to_vec(),
        "c" => b"#include <stdio.h>\n\nint main(void) {\n    printf(\"Hello\\n\");\n    return 0;\n}\n".to_vec(),
        "cpp" => b"#include <iostream>\n\nint main() {\n    std::cout << \"Hello\\n\";\n    return 0;\n}\n".to_vec(),
        "java" => b"public class Main {\n    public static void main(String[] args) {\n        System.out.println(\"Hello\");\n    }\n}\n".to_vec(),
        "bat" => b"@echo off\r\n\r\npause\r\n".to_vec(),
        _ => Vec::new(),
    }
}

const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const RELS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

fn types(part: &str, kind: &str, extra: &str) -> String {
    format!("{XML}<Types xmlns=\"{TYPES}\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"{part}\" ContentType=\"application/vnd.openxmlformats-officedocument.{kind}+xml\"/>{extra}</Types>")
}

fn root_rels(target: &str) -> String {
    format!("{XML}<Relationships xmlns=\"{RELS}\"><Relationship Id=\"rId1\" Type=\"{OFFICE_REL}/officeDocument\" Target=\"{target}\"/></Relationships>")
}

fn docx() -> Vec<u8> {
    let body = format!("{XML}<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body><w:p/><w:sectPr/></w:body></w:document>");
    zip(&[
        ("[Content_Types].xml", types("/word/document.xml", "wordprocessingml.document.main", "")),
        ("_rels/.rels", root_rels("word/document.xml")),
        ("word/document.xml", body),
    ])
}

fn xlsx() -> Vec<u8> {
    let main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let sheet_type = "<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>";
    zip(&[
        ("[Content_Types].xml", types("/xl/workbook.xml", "spreadsheetml.sheet.main", sheet_type)),
        ("_rels/.rels", root_rels("xl/workbook.xml")),
        ("xl/workbook.xml", format!("{XML}<workbook xmlns=\"{main}\" xmlns:r=\"{OFFICE_REL}\"><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>")),
        ("xl/_rels/workbook.xml.rels", format!("{XML}<Relationships xmlns=\"{RELS}\"><Relationship Id=\"rId1\" Type=\"{OFFICE_REL}/worksheet\" Target=\"worksheets/sheet1.xml\"/></Relationships>")),
        ("xl/worksheets/sheet1.xml", format!("{XML}<worksheet xmlns=\"{main}\"><sheetData/></worksheet>")),
    ])
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// A zip archive without compression, which is all an Office document needs.
fn zip(files: &[(&str, String)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut dir = Vec::new();
    for (name, text) in files {
        let (data, at) = (text.as_bytes(), out.len() as u32);
        // Shared by both headers: version, flags, method, time, date (1 Jan 2024), crc, sizes, name length, extra length.
        let mut common = Vec::new();
        common.extend(20u16.to_le_bytes());
        common.extend([0u8; 6]);
        common.extend(0x5821u16.to_le_bytes());
        common.extend(crc32(data).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());

        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(data);

        dir.extend(b"PK\x01\x02");
        dir.extend(20u16.to_le_bytes());
        dir.extend(&common);
        dir.extend([0u8; 10]);
        dir.extend(at.to_le_bytes());
        dir.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&dir);
    out.extend(b"PK\x05\x06");
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((dir.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn template_names_are_usable() {
        for t in TEMPLATES.iter() {
            assert!(crate::paths::valid_file_name(t.file), "{}", t.file);
            assert!(t.file.contains('.'));
        }
        assert!(contents("excel").starts_with(b"PK"));
        // Lets a test script open the archives with another zip reader.
        if let Some(d) = std::env::var_os("NONET_TEMPLATE_OUT") {
            for id in ["word", "excel"] {
                std::fs::write(std::path::Path::new(&d).join(find(id).unwrap().file), contents(id)).unwrap();
            }
        }
    }
}
