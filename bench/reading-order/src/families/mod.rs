//! The page families. Ids, seeds and generators are fixed: changing one changes its numbers.

use crate::page::Page;
use crate::rng::Rng;

mod bank_statement;
mod cards;
mod contract;
mod cv;
mod cv_sidebar;
mod form;
mod gov_form;
mod invoice;
mod letter;
mod newsletter;
mod paper;
mod poster;
mod prose_columns;
mod receipt;
mod resume;
mod scan_skew;
mod slides;

pub struct Family {
    pub id: &'static str,
    /// The generator's name in the review probe, for comparing with old numbers.
    pub probe_name: &'static str,
    pub seed: u64,
    pub generate: fn(&mut Rng) -> Page,
}

pub const FAMILIES: &[Family] = &[
    Family { id: "prose-columns", probe_name: "g_prose", seed: 0x1234_5678_9ABC_DEF1, generate: prose_columns::generate },
    Family { id: "cards", probe_name: "g_cards", seed: 0x0BAD_CAFE_1234_5679, generate: cards::generate },
    Family { id: "scan-skew", probe_name: "g_ocr", seed: 0x0DDB_A11D_EADB_EEF1, generate: scan_skew::generate },
    Family { id: "cv-sidebar", probe_name: "g_side", seed: 0x5EED_5EED_5EED_5EE1, generate: cv_sidebar::generate },
    Family { id: "letter", probe_name: "g_inv", seed: 0x7777_1234_ABCD_0001, generate: letter::generate },
    Family { id: "form", probe_name: "f_form", seed: 0xF0F0_1234_5678_0001, generate: form::generate },
    Family { id: "newsletter", probe_name: "f_news", seed: 0xF0F0_1234_5678_0002, generate: newsletter::generate },
    Family { id: "paper", probe_name: "f_paper", seed: 0xF0F0_1234_5678_0003, generate: paper::generate },
    Family { id: "slides", probe_name: "f_slide", seed: 0xF0F0_1234_5678_0004, generate: slides::generate },
    Family { id: "receipt", probe_name: "f_receipt", seed: 0xF0F0_1234_5678_0005, generate: receipt::generate },
    Family { id: "invoice", probe_name: "f_inv2", seed: 0xF0F0_1234_5678_0006, generate: invoice::generate },
    Family { id: "contract", probe_name: "n_legal", seed: 0xABCD_0005_0000_0001, generate: contract::generate },
    Family { id: "bank-statement", probe_name: "n_bank", seed: 0xABCD_0005_0000_0002, generate: bank_statement::generate },
    Family { id: "gov-form", probe_name: "n_gov", seed: 0xABCD_0005_0000_0003, generate: gov_form::generate },
    Family { id: "poster", probe_name: "n_poster", seed: 0xABCD_0005_0000_0004, generate: poster::generate },
    Family { id: "resume", probe_name: "n_resume", seed: 0xABCD_0005_0000_0005, generate: resume::generate },
    Family { id: "cv", probe_name: "cv", seed: 0xC0FF_EE12_3456_789B, generate: cv::generate },
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    /// Everything a page holds, as text, so two pages can be compared.
    fn fingerprint(p: &Page) -> String {
        let mut s = format!("{}\n{}\n{}\n", p.cluster, p.desc, p.runs.text);
        for r in &p.runs.runs {
            let _ = writeln!(s, "{} {} {:?} {:?} {:?} {:?} {:?} {:?}", r.start, r.end, r.x0, r.y0, r.x1, r.y1, r.size, r.space);
        }
        let _ = write!(s, "{:?}", p.truths);
        s
    }

    #[test]
    fn generators_are_deterministic() {
        for f in FAMILIES {
            let (mut a, mut b) = (Rng(f.seed), Rng(f.seed));
            for i in 0..200 {
                let (pa, pb) = ((f.generate)(&mut a), (f.generate)(&mut b));
                assert_eq!(fingerprint(&pa), fingerprint(&pb), "{} page {i} differs between two runs", f.id);
            }
        }
    }
}
