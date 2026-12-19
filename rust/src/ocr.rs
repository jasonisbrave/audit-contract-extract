//! 合同页面读取：PDF 文本层优先，扫描页/图片走本地纯 Rust OCR。
//!
//! OCR 依赖（均在本地、无网络、无 Python）：
//! - `pure-onnx-ocr`（tract 纯 Rust ONNX 推理）
//! - 内嵌的 PP-OCRv6 small 检测/识别 ONNX 模型与字符字典（`rust/models/ppocrv6/`）

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

use hayro::hayro_interpret::font::GlyphRun;
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::hayro_syntax::Pdf;
use hayro::kurbo::{Affine, BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use image::DynamicImage;
use pdf_inspector::{
    extract_text_with_positions_mem_with_options, PositionFrame, PositionOptions, TextItem,
};
use pure_onnx_ocr::{default_inference_threads, OcrEngine, OcrEngineBuilder};

use crate::types::{LineRecord, PageRecord};

/// 文本层字符数阈值：低于该值的页在 auto 模式下改用 OCR。
pub const TEXT_MIN_CHARS: usize = 40;

/// 对外契约保留的 provider 取值（兼容原 Python/RapidOCR 参数）。
pub const OCR_PROVIDER: &str = "rapidocr";
/// 实际推理引擎说明，用于 selfcheck/错误信息。
pub const OCR_ENGINE_NAME: &str = "pure-onnx-ocr (tract, 纯 Rust ONNX 推理)";
/// 模型说明。
pub const OCR_MODEL_NAME: &str = "PP-OCRv6 small（内嵌 ONNX，检测+识别）";

const DET_MODEL: &[u8] = include_bytes!("../models/ppocrv6/PP-OCRv6_det_small.onnx");
const REC_MODEL: &[u8] = include_bytes!("../models/ppocrv6/PP-OCRv6_rec_small.onnx");
const DICT_TEXT: &str = include_str!("../models/ppocrv6/ch_dict.txt");

static OCR_ENGINE: OnceLock<std::result::Result<OcrEngine, String>> = OnceLock::new();

/// 内嵌模型非空即视为本地 OCR 可用；真正的引擎初始化在首次 OCR 时进行。
pub fn ocr_available() -> bool {
    !DET_MODEL.is_empty() && !REC_MODEL.is_empty() && !DICT_TEXT.trim().is_empty()
}

/// 不可用时的明确说明（含所需依赖），用于错误信息与 selfcheck。
pub fn ocr_dependency_detail() -> String {
    format!(
        "本地 OCR 需要 {} 与 {} 模型；当前二进制内嵌依赖：{}，模型：{}",
        "PP-OCRv6 small det/rec ONNX", "纯 Rust ONNX 运行时", OCR_ENGINE_NAME, OCR_MODEL_NAME
    )
}

fn ocr_engine() -> std::result::Result<&'static OcrEngine, String> {
    let result = OCR_ENGINE.get_or_init(|| {
        if !ocr_available() {
            return Err(ocr_dependency_detail());
        }
        let builder = OcrEngineBuilder::new()
            .det_model_bytes(DET_MODEL.to_vec())
            .rec_model_bytes(REC_MODEL.to_vec())
            .dictionary_text(DICT_TEXT)
            .inference_threads(default_inference_threads());
        builder
            .build()
            .map_err(|error| format!("本地 OCR 引擎初始化失败（{}）：{error}", OCR_ENGINE_NAME))
    });
    match result {
        Ok(engine) => Ok(engine),
        Err(message) => Err(message.clone()),
    }
}

fn line_from_ocr(result: &pure_onnx_ocr::OcrResult) -> Option<LineRecord> {
    let text = result.text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    let points = result.bounding_box.exterior().points();
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for point in points {
        xs.push(point.x());
        ys.push(point.y());
    }
    if xs.is_empty() || ys.is_empty() {
        return None;
    }
    let min_x = xs.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_x = xs.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    let min_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
    let max_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    Some(LineRecord {
        text,
        bbox: [min_x, min_y, max_x, max_y],
        score: result.confidence as f64,
    })
}

/// 对已解码图片执行本地 OCR。返回空 Vec 表示未检测到文字。
pub fn ocr_image(image: &DynamicImage) -> std::result::Result<Vec<LineRecord>, String> {
    let engine = ocr_engine()?;
    let results = engine
        .run_from_image(image)
        .map_err(|error| format!("本地 OCR 识别失败（{}）：{error}", OCR_ENGINE_NAME))?;
    let mut lines: Vec<LineRecord> = results.iter().filter_map(line_from_ocr).collect();
    // 稳定按阅读顺序（上到下、左到右）排列；同一行内文本仍由引擎决定。
    lines.sort_by(|a, b| {
        let ay = (a.bbox[1] + a.bbox[3]) / 2.0;
        let by = (b.bbox[1] + b.bbox[3]) / 2.0;
        ay.total_cmp(&by).then_with(|| a.bbox[0].total_cmp(&b.bbox[0]))
    });
    Ok(lines)
}

fn ocr_page_record(page: u32, lines: Vec<LineRecord>) -> PageRecord {
    let text = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    PageRecord {
        page,
        method: "ocr".to_string(),
        text,
        lines,
    }
}

/// 把 PDF 文本项按基线聚合成行，输出与 PyMuPDF 行结构等价的记录。
fn build_text_lines(items: &[&TextItem], page_height: f64) -> Vec<LineRecord> {
    struct LineAcc<'a> {
        baseline: f64,
        height: f64,
        items: Vec<&'a TextItem>,
    }

    let mut sorted: Vec<&TextItem> = items
        .iter()
        .copied()
        .filter(|item| !item.text.trim().is_empty())
        .collect();
    sorted.sort_by(|a, b| {
        b.y.total_cmp(&a.y)
            .then_with(|| a.x.total_cmp(&b.x))
    });

    let mut lines: Vec<LineAcc> = Vec::new();
    for item in sorted {
        let font_height = if item.height > 0.0 {
            item.height as f64
        } else {
            (item.font_size as f64).max(1.0)
        };
        let mut best: Option<(usize, f64)> = None;
        for (index, line) in lines.iter().enumerate() {
            let tolerance = 2.0_f64.max(0.45 * line.height.max(font_height));
            let diff = (line.baseline - item.y as f64).abs();
            if diff <= tolerance && best.map_or(true, |(_, best_diff)| diff < best_diff) {
                best = Some((index, diff));
            }
        }
        match best {
            Some((index, _)) => {
                let line = &mut lines[index];
                line.height = line.height.max(font_height);
                line.items.push(item);
            }
            None => lines.push(LineAcc {
                baseline: item.y as f64,
                height: font_height,
                items: vec![item],
            }),
        }
    }

    lines.sort_by(|a, b| b.baseline.total_cmp(&a.baseline));
    lines
        .into_iter()
        .map(|mut line| {
            line.items.sort_by(|a, b| a.x.total_cmp(&b.x));
            let text = line
                .items
                .iter()
                .map(|item| item.text.as_str())
                .collect::<String>()
                .trim()
                .to_string();
            let min_x = line
                .items
                .iter()
                .map(|item| item.x as f64)
                .fold(f64::INFINITY, f64::min);
            let max_x = line
                .items
                .iter()
                .map(|item| item.x as f64 + item.width as f64)
                .fold(f64::NEG_INFINITY, f64::max);
            let top = line
                .items
                .iter()
                .map(|item| page_height - (item.y as f64 + item.height.max(item.font_size) as f64))
                .fold(f64::INFINITY, f64::min);
            let bottom = line
                .items
                .iter()
                .map(|item| page_height - item.y as f64)
                .fold(f64::NEG_INFINITY, f64::max);
            LineRecord {
                text,
                bbox: [min_x, top, max_x, bottom],
                score: 1.0,
            }
        })
        .filter(|line| !line.text.is_empty())
        .collect()
}

/// hayro 逐字形提取（处理无 ToUnicode 的预定义 CMap，如 UniGB-UTF16-H）。
struct GlyphCollector {
    page_height: f64,
    glyphs: Vec<RawGlyph>,
}

struct RawGlyph {
    text: String,
    bbox: [f64; 4],
    baseline: f64,
}

impl GlyphCollector {
    fn new(page_height: f64) -> Self {
        Self {
            page_height,
            glyphs: Vec::new(),
        }
    }

    fn into_lines(self) -> Vec<LineRecord> {
        struct LineAcc {
            baseline: f64,
            height: f64,
            glyphs: Vec<RawGlyph>,
        }

        let mut glyphs: Vec<RawGlyph> = self
            .glyphs
            .into_iter()
            .filter(|glyph| !glyph.text.is_empty())
            .collect();
        glyphs.sort_by(|a, b| {
            a.baseline
                .total_cmp(&b.baseline)
                .then_with(|| a.bbox[0].total_cmp(&b.bbox[0]))
        });

        let mut lines: Vec<LineAcc> = Vec::new();
        for glyph in glyphs {
            let height = (glyph.bbox[3] - glyph.bbox[1]).max(1.0);
            let mut best: Option<(usize, f64)> = None;
            for (index, line) in lines.iter().enumerate() {
                let tolerance = 2.0_f64.max(0.45 * line.height.max(height));
                let diff = (line.baseline - glyph.baseline).abs();
                if diff <= tolerance && best.map_or(true, |(_, best_diff)| diff < best_diff) {
                    best = Some((index, diff));
                }
            }
            match best {
                Some((index, _)) => {
                    let line = &mut lines[index];
                    line.height = line.height.max(height);
                    line.glyphs.push(glyph);
                }
                None => lines.push(LineAcc {
                    baseline: glyph.baseline,
                    height,
                    glyphs: vec![glyph],
                }),
            }
        }

        lines.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
        lines
            .into_iter()
            .filter_map(|mut line| {
                line.glyphs.sort_by(|a, b| a.bbox[0].total_cmp(&b.bbox[0]));
                let height = line.height.max(1.0);
                let mut text = String::new();
                let mut previous_right: Option<f64> = None;
                let mut min_x = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for glyph in &line.glyphs {
                    if let Some(right) = previous_right {
                        let gap = glyph.bbox[0] - right;
                        let last_is_space = text
                            .chars()
                            .last()
                            .map(|c| c.is_whitespace())
                            .unwrap_or(true);
                        let next_is_space = glyph
                            .text
                            .chars()
                            .next()
                            .map(|c| c.is_whitespace())
                            .unwrap_or(true);
                        if gap > 0.25 * height && !last_is_space && !next_is_space {
                            text.push(' ');
                        }
                    }
                    text.push_str(&glyph.text);
                    previous_right = Some(glyph.bbox[2]);
                    min_x = min_x.min(glyph.bbox[0]);
                    max_x = max_x.max(glyph.bbox[2]);
                    min_y = min_y.min(glyph.bbox[1]);
                    max_y = max_y.max(glyph.bbox[3]);
                }
                let text = text.trim().to_string();
                if text.is_empty() {
                    return None;
                }
                Some(LineRecord {
                    text,
                    bbox: [min_x, min_y, max_x, max_y],
                    score: 1.0,
                })
            })
            .collect()
    }
}

impl Device<'_> for GlyphCollector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'_>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }

    fn draw_glyph_run(&mut self, glyph_run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        let page_height = self.page_height;
        for glyph in glyph_run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => "\u{FFFD}".to_string(),
            };
            if text.is_empty() {
                continue;
            }
            let transform = props.transform * glyph.transform();
            let p0 = transform * Point::ZERO;
            // hayro 的字形空间以 1/1000 em 为单位（渲染器按 d * 1000 计算 ppem）。
            let corners = [
                p0,
                transform * Point::new(1000.0, 0.0),
                transform * Point::new(0.0, 1000.0),
                transform * Point::new(1000.0, 1000.0),
            ];
            let mut min_x = f64::INFINITY;
            let mut max_x = f64::NEG_INFINITY;
            let mut min_y = f64::INFINITY;
            let mut max_y = f64::NEG_INFINITY;
            for point in corners {
                let x = point.x;
                let y = page_height - point.y;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
            self.glyphs.push(RawGlyph {
                text,
                bbox: [min_x, min_y, max_x, max_y],
                baseline: page_height - p0.y,
            });
        }
    }

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}

    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}
}

/// 用 hayro 的预定义 CMap/字体解码提取单页文本行。
fn extract_glyph_lines(pdf: &Pdf, page_index: usize, page_height: f64) -> Vec<LineRecord> {
    let mut collector = GlyphCollector::new(page_height);
    let settings = InterpreterSettings::default();
    let cache = InterpreterCache::new();
    let page = &pdf.pages()[page_index];
    let mut context = Context::new(
        Affine::IDENTITY,
        Rect::new(0.0, 0.0, 1.0, 1.0),
        &cache,
        pdf.xref(),
        settings,
    );
    interpret_page(page, &mut context, &mut collector);
    collector.into_lines()
}

fn render_page<'a>(
    pdf: &'a Pdf,
    cache: &RenderCache<'a>,
    interpreter_settings: &InterpreterSettings,
    page_index: usize,
    dpi: u32,
) -> std::result::Result<DynamicImage, String> {
    let page = &pdf.pages()[page_index];
    let scale = dpi.max(1) as f32 / 72.0;
    let pixmap_settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let rendered = render(
        page,
        cache,
        interpreter_settings,
        &RenderSettings::default(),
        &pixmap_settings,
    );
    let png = rendered
        .into_png()
        .map_err(|error| format!("PDF 第 {} 页渲染失败：{error:?}", page_index + 1))?;
    image::load_from_memory(&png)
        .map_err(|error| format!("PDF 第 {} 页渲染结果解码失败：{error}", page_index + 1))
}

/// 按 `ocr_mode` 读取 PDF/图片为页面记录。
pub fn extract_pages(
    path: &Path,
    ocr_mode: &str,
    dpi: u32,
    max_pages: i64,
) -> std::result::Result<Vec<PageRecord>, String> {
    let suffix = path
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy().to_lowercase()))
        .unwrap_or_default();

    if matches!(
        suffix.as_str(),
        ".png" | ".jpg" | ".jpeg" | ".bmp" | ".tif" | ".tiff"
    ) {
        if ocr_mode == "text_layer_only" {
            return Err("图片没有文本层；请用 auto/force_ocr".to_string());
        }
        if !ocr_available() {
            return Err(format!("本地 OCR 不可用：{}", ocr_dependency_detail()));
        }
        let image = image::open(path)
            .map_err(|error| format!("无法读取图片 {}：{error}", path.display()))?;
        let lines = ocr_image(&image)?;
        return Ok(vec![ocr_page_record(1, lines)]);
    }
    if suffix != ".pdf" {
        return Err(format!(
            "不支持的合同格式：{suffix}（支持 PDF/PNG/JPG）"
        ));
    }

    let bytes = std::fs::read(path)
        .map_err(|error| format!("无法读取合同文件 {}：{error}", path.display()))?;
    let pdf = Pdf::new(bytes.clone()).map_err(|error| format!("无法解析 PDF：{error:?}"))?;
    let page_count = pdf.pages().len();
    if page_count as i64 > max_pages {
        return Err(format!("页数 {page_count} 超过上限 {max_pages}"));
    }

    // pdf-inspector 对带 ToUnicode 的 PDF 解码更稳；解析失败或出现 U+FFFD 时，
    // 用 hayro 的预定义 CMap/字体解码逐页回退。
    let items = extract_text_with_positions_mem_with_options(
        &bytes,
        None,
        PositionOptions::new().frame(PositionFrame::Display),
    )
    .unwrap_or_default();

    let mut items_by_page: BTreeMap<u32, Vec<&TextItem>> = BTreeMap::new();
    for item in &items {
        items_by_page.entry(item.page).or_default().push(item);
    }

    let page_heights: Vec<f64> = pdf
        .pages()
        .iter()
        .map(|page| page.render_dimensions().1 as f64)
        .collect();
    let page_lines: Vec<Vec<LineRecord>> = (0..page_count)
        .map(|index| {
            let page_number = index as u32 + 1;
            let height = page_heights.get(index).copied().unwrap_or(0.0);
            let page_items = items_by_page
                .get(&page_number)
                .map(|value| value.as_slice())
                .unwrap_or(&[]);
            let primary = build_text_lines(page_items, height);
            let needs_fallback = primary.is_empty()
                || primary.iter().any(|line| line.text.contains('\u{FFFD}'));
            if needs_fallback {
                let fallback = extract_glyph_lines(&pdf, index, height);
                if !fallback.is_empty() {
                    return fallback;
                }
            }
            primary
        })
        .collect();
    let page_texts: Vec<String> = page_lines
        .iter()
        .map(|lines| {
            if lines.is_empty() {
                String::new()
            } else {
                format!(
                    "{}\n",
                    lines
                        .iter()
                        .map(|line| line.text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }
        })
        .collect();

    let interpreter_settings = InterpreterSettings::default();
    let cache = RenderCache::new();
    let mut pages = Vec::with_capacity(page_count);
    for index in 0..page_count {
        let page_number = index as u32 + 1;
        let raw_text = &page_texts[index];
        let use_text = ocr_mode != "force_ocr"
            && raw_text.trim().chars().count() >= TEXT_MIN_CHARS;
        if ocr_mode == "text_layer_only" && !use_text {
            return Err(format!(
                "第 {page_number} 页没有足够文本层；请用 auto/force_ocr"
            ));
        }
        if use_text {
            pages.push(PageRecord {
                page: page_number,
                method: "text".to_string(),
                text: raw_text.clone(),
                lines: page_lines[index].clone(),
            });
            continue;
        }
        if !ocr_available() {
            return Err(format!(
                "第 {page_number} 页需要 OCR，但本地 OCR 不可用：{}",
                ocr_dependency_detail()
            ));
        }
        let image = render_page(&pdf, &cache, &interpreter_settings, index, dpi)?;
        let lines = ocr_image(&image)
            .map_err(|error| format!("第 {page_number} 页 OCR 失败：{error}"))?;
        pages.push(ocr_page_record(page_number, lines));
    }
    Ok(pages)
}
