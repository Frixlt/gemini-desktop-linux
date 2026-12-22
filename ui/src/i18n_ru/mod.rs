#![allow(unused_imports)]
mod part_1;
mod part_2;

pub(crate) fn lookup_ru(en: &str) -> Option<&'static str> {
    part_1::lookup_ru_part_1(en).or_else(|| part_2::lookup_ru_part_2(en))
}
