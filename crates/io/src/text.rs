#![allow(non_snake_case)]
mod id{include!("../../../strings/id/io.rs");}
mod en{include!("../../../strings/en/io.rs");}
use std::sync::atomic::{AtomicBool,Ordering};
static EN:AtomicBool=AtomicBool::new(false);
pub fn set_english(en:bool){EN.store(en,Ordering::Relaxed);font_editor_core::set_english(en);}
pub fn MISSING()->&'static str{if EN.load(Ordering::Relaxed){en::MISSING}else{id::MISSING}}
pub fn UNSUPPORTED()->&'static str{if EN.load(Ordering::Relaxed){en::UNSUPPORTED}else{id::UNSUPPORTED}}
pub fn INVALID()->&'static str{if EN.load(Ordering::Relaxed){en::INVALID}else{id::INVALID}}
pub fn PATH()->&'static str{if EN.load(Ordering::Relaxed){en::PATH}else{id::PATH}}
pub fn SYMLINK()->&'static str{if EN.load(Ordering::Relaxed){en::SYMLINK}else{id::SYMLINK}}
pub fn READBACK()->&'static str{if EN.load(Ordering::Relaxed){en::READBACK}else{id::READBACK}}
pub fn LOAD()->&'static str{if EN.load(Ordering::Relaxed){en::LOAD}else{id::LOAD}}
pub fn SAVE()->&'static str{if EN.load(Ordering::Relaxed){en::SAVE}else{id::SAVE}}
pub fn NAME_INVALID()->&'static str{if EN.load(Ordering::Relaxed){en::NAME_INVALID}else{id::NAME_INVALID}}
pub fn EXISTS()->&'static str{if EN.load(Ordering::Relaxed){en::EXISTS}else{id::EXISTS}}
pub fn IN_USE()->&'static str{if EN.load(Ordering::Relaxed){en::IN_USE}else{id::IN_USE}}
pub fn KEEP_ONE()->&'static str{if EN.load(Ordering::Relaxed){en::KEEP_ONE}else{id::KEEP_ONE}}
pub fn COLLISION()->&'static str{if EN.load(Ordering::Relaxed){en::COLLISION}else{id::COLLISION}}
pub fn EMPTY()->&'static str{if EN.load(Ordering::Relaxed){en::EMPTY}else{id::EMPTY}}
pub fn CHAR_EXISTS()->&'static str{if EN.load(Ordering::Relaxed){en::CHAR_EXISTS}else{id::CHAR_EXISTS}}
pub fn DRIFT()->&'static str{if EN.load(Ordering::Relaxed){en::DRIFT}else{id::DRIFT}}

pub fn GASP_ORDER()->&'static str{if EN.load(Ordering::Relaxed){en::GASP_ORDER}else{id::GASP_ORDER}}
pub fn JOURNAL()->&'static str{if EN.load(Ordering::Relaxed){en::JOURNAL}else{id::JOURNAL}}
pub fn PROJECT_LINK()->&'static str{if EN.load(Ordering::Relaxed){en::PROJECT_LINK}else{id::PROJECT_LINK}}
pub fn RENAME_FEATURES()->&'static str{if EN.load(Ordering::Relaxed){en::RENAME_FEATURES}else{id::RENAME_FEATURES}}
pub fn FOLDER_NOT_FOUND()->&'static str{if EN.load(Ordering::Relaxed){en::FOLDER_NOT_FOUND}else{id::FOLDER_NOT_FOUND}}
pub fn is_english()->bool{EN.load(Ordering::Relaxed)}
pub fn project_word(en_lang:bool)->&'static str{if en_lang{en::PROJECT_WORD}else{id::PROJECT_WORD}}
