#[cfg(feature="fontc-probe")]
#[test]fn stage2_fontc_library_three_glyphs_ttf(){
 use font_editor_io::Document;use font_editor_core::{Glyph,rectangle};
 let root=std::env::temp_dir().join(format!("ZZTest-fontc-stage2-{}",std::process::id()));std::fs::create_dir_all(&root).unwrap();let path=root.join("ZZTest.ufo");
 let mut d=Document::default();d.font.font_info.family_name=Some("ZZTest Font".into());d.font.font_info.style_name=Some("Regular".into());
 for ch in ['A','B','C']{let n=d.ensure_char(ch);let mut g=Glyph::default();g.contours.push(rectangle((100.,0.).into(),(400.,700.).into()));d.set_model(&n,&g).unwrap();}d.remove("a").unwrap();d.save_project(&path).unwrap();
 let bytes=font_editor_io::compile_probe(&path).unwrap();assert_eq!(&bytes[..4],&[0,1,0,0]);let tables=u16::from_be_bytes([bytes[4],bytes[5]])as usize;let tags:Vec<_>=(0..tables).map(|i|&bytes[12+i*16..16+i*16]).collect();assert!(tags.contains(&b"glyf".as_slice()));assert!(tags.contains(&b"cmap".as_slice()));let maxp=(0..tables).find(|i|&bytes[12+i*16..16+i*16]==b"maxp").unwrap();let p=12+maxp*16;let offset=u32::from_be_bytes(bytes[p+8..p+12].try_into().unwrap())as usize;assert_eq!(u16::from_be_bytes([bytes[offset+4],bytes[offset+5]]),4);std::fs::remove_dir_all(root).unwrap();
}
