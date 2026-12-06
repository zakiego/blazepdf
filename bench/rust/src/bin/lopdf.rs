use std::collections::BTreeMap;

use lopdf::{Document, Object, ObjectId};
use pdf_bench_rust::{AnyResult, Outcome, run};

fn count(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = Document::load(&inputs[0])?;
    Ok(Outcome { pages: doc.get_pages().len(), text: None })
}

fn extract(inputs: &[String], _: &str) -> AnyResult<Outcome> {
    let doc = Document::load(&inputs[0])?;
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    let mut parts = Vec::with_capacity(pages.len());
    for p in &pages {
        parts.push(doc.extract_text(&[*p])?);
    }
    Ok(Outcome { pages: pages.len(), text: Some(parts.join("\x0c")) })
}

// Follows lopdf's own examples/merge.rs, minus the bookmarks.
fn merge(inputs: &[String], output: &str) -> AnyResult<Outcome> {
    let mut max_id = 1;
    let mut pages_map: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut out = Document::with_version("1.5");
    for path in inputs {
        let mut doc = Document::load(path)?;
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;
        for (_, id) in doc.get_pages() {
            pages_map.insert(id, doc.get_object(id)?.to_owned());
        }
        objects.extend(doc.objects);
    }
    let mut catalog: Option<(ObjectId, Object)> = None;
    let mut pages_root: Option<(ObjectId, Object)> = None;
    for (id, obj) in objects {
        match obj.type_name().unwrap_or(b"") {
            b"Catalog" => catalog = Some((catalog.map(|c| c.0).unwrap_or(id), obj)),
            b"Pages" => {
                if let Ok(d) = obj.as_dict() {
                    let mut d = d.clone();
                    if let Some((_, ref old)) = pages_root {
                        if let Ok(od) = old.as_dict() {
                            d.extend(od);
                        }
                    }
                    pages_root = Some((pages_root.map(|p| p.0).unwrap_or(id), Object::Dictionary(d)));
                }
            }
            b"Page" | b"Outlines" | b"Outline" => {}
            _ => {
                out.objects.insert(id, obj);
            }
        }
    }
    let (pages_id, pages_obj) = pages_root.ok_or("no Pages root")?;
    let (catalog_id, catalog_obj) = catalog.ok_or("no Catalog")?;
    for (id, obj) in &pages_map {
        if let Ok(d) = obj.as_dict() {
            let mut d = d.clone();
            d.set("Parent", pages_id);
            out.objects.insert(*id, Object::Dictionary(d));
        }
    }
    let n = pages_map.len();
    let mut d = pages_obj.as_dict()?.clone();
    d.remove(b"Parent");
    d.set("Count", n as u32);
    d.set("Kids", pages_map.into_keys().map(Object::Reference).collect::<Vec<_>>());
    out.objects.insert(pages_id, Object::Dictionary(d));
    let mut c = catalog_obj.as_dict()?.clone();
    c.set("Pages", pages_id);
    c.remove(b"Outlines");
    out.objects.insert(catalog_id, Object::Dictionary(c));
    out.trailer.set("Root", catalog_id);
    out.max_id = out.objects.len() as u32;
    out.renumber_objects();
    out.save(output)?;
    Ok(Outcome { pages: n, text: None })
}

fn main() {
    run(&[("count", count), ("extract", extract), ("merge", merge)], "0.48.0");
}
