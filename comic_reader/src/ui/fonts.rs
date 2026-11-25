use crate::prelude::*;
use std::sync::OnceLock;

const SYSTEM_FONT_DATA_KEY: &str = "system-text-font";
const FONT_AWESOME_DATA_KEY: &str = "fa-solid";
const PREFERRED_CJK_FAMILIES: &[&str] = &[
    "Noto Sans CJK JP",
    "Noto Sans JP",
    "Yu Gothic UI",
    "Yu Gothic",
    "Meiryo",
    "Noto Sans CJK SC",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    "Noto Sans CJK TC",
    "Microsoft JhengHei",
    "Noto Sans CJK KR",
    "Malgun Gothic",
];

struct SystemFontCatalog {
    database: fontdb::Database,
    families: Vec<String>,
}

static SYSTEM_FONTS: OnceLock<SystemFontCatalog> = OnceLock::new();

fn system_fonts() -> &'static SystemFontCatalog {
    SYSTEM_FONTS.get_or_init(|| {
        let mut database = fontdb::Database::new();
        database.load_system_fonts();

        let mut families = database
            .faces()
            .flat_map(|face| face.families.iter().map(|(family, _)| family.clone()))
            .filter(|family| !family.trim().is_empty())
            .collect::<Vec<_>>();
        families.sort_by_key(|family| family.to_lowercase());
        families.dedup_by(|left, right| left.eq_ignore_ascii_case(right));

        SystemFontCatalog { database, families }
    })
}

pub(crate) fn system_font_families() -> &'static [String] {
    &system_fonts().families
}

fn load_font_family(family: &str) -> Result<FontData, String> {
    let database = &system_fonts().database;
    let families = [fontdb::Family::Name(family)];
    let query = fontdb::Query {
        families: &families,
        weight: fontdb::Weight::NORMAL,
        stretch: fontdb::Stretch::Normal,
        style: fontdb::Style::Normal,
    };
    let face = database
        .query(&query)
        .ok_or_else(|| format!("System font family '{family}' is unavailable"))?;
    let (bytes, index) = database
        .with_face_data(face, |data, index| (data.to_vec(), index))
        .ok_or_else(|| format!("Could not read system font family '{family}'"))?;

    let mut font = FontData::from_owned(bytes);
    font.index = index;
    Ok(font)
}

fn automatic_cjk_font() -> Option<FontData> {
    let available = system_font_families();
    PREFERRED_CJK_FAMILIES.iter().find_map(|preferred| {
        available
            .iter()
            .find(|family| family.eq_ignore_ascii_case(preferred))
            .and_then(|family| load_font_family(family).ok())
    })
}

pub(crate) fn setup_fonts(
    ctx: &egui::Context,
    selected_system_font: Option<&str>,
) -> Result<(), String> {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        FONT_AWESOME_DATA_KEY.to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fa-solid-900.ttf"
        ))),
    );
    fonts.families.insert(
        FontFamily::Name("FontAwesome".into()),
        vec![FONT_AWESOME_DATA_KEY.to_owned()],
    );

    let system_font = match selected_system_font {
        Some(family) => Some(load_font_family(family)?),
        None => automatic_cjk_font(),
    };
    let proportional = fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .ok_or_else(|| "Proportional font family is missing".to_string())?;
    if let Some(system_font) = system_font {
        fonts.font_data.insert(
            SYSTEM_FONT_DATA_KEY.to_owned(),
            std::sync::Arc::new(system_font),
        );
        proportional.insert(0, SYSTEM_FONT_DATA_KEY.to_owned());
    }
    proportional.push(FONT_AWESOME_DATA_KEY.to_owned());

    ctx.set_fonts(fonts);
    Ok(())
}
