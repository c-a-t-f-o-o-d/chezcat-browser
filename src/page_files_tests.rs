use super::*;
use crate::wire::across;

#[test]
fn a_file_elsewhere_looks_like_none() {
    let folder = std::env::temp_dir().join(format!("chezcat-page-files-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("site/inner")).unwrap();
    std::fs::write(folder.join("site/inner/a.html"), "a").unwrap();
    std::fs::write(folder.join("secret.html"), "b").unwrap();
    let site = navigation::explicit(&folder.join("site/inner/a.html")).unwrap().root.unwrap().parent().unwrap().to_path_buf();
    let found = |name: &str| place(&site.join(name), &site);
    assert_eq!(found("inner/../inner/a.html"), Ok(site.join("inner").join("a.html")));
    let missing = found("inner/../missing.html").unwrap_err();
    assert!(missing.starts_with("Cannot resolve file"), "{missing}");
    for name in ["../secret.html", "../missing.html", "inner/../../secret.html", "../site-of-others/a.html", "../site/../missing.html"] {
        assert_eq!(found(name), Err(navigation::OUTSIDE.into()), "{name}");
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// What a page process gets of each font is enough to read the same font.
#[cfg(windows)]
#[test]
fn fonts_of_the_list_cross_with_all_that_a_page_reads() {
    let mut fonts = 0;
    for number in 0.. {
        let Some(letters) = FontLetters::read(number) else { break };
        let font = across(FontFile::read(number).unwrap());
        crate::fonts::tests::same_letters(&across(letters), &font, &['x', '漢', '한', 'あ', '😀', '√', '\u{10fffd}']);
        fonts += 1;
    }
    assert_eq!(fonts, crate::fonts::tests::ON_NEED);
    assert!(FontFile::read(fonts).is_none() && FontFile::read(usize::MAX).is_none() && FontLetters::read(usize::MAX).is_none());
}
