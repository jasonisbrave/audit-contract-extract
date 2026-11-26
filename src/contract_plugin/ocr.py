from __future__ import annotations

import tempfile
from pathlib import Path
from typing import Any

import pymupdf

TEXT_MIN_CHARS = 40
_ENGINE: Any | None = None


def ocr_available() -> bool:
    try:
        import rapidocr  # noqa: F401
    except Exception:
        return False
    return True


def _engine() -> Any:
    global _ENGINE
    if _ENGINE is None:
        from rapidocr import RapidOCR

        _ENGINE = RapidOCR()
    return _ENGINE


def _line_from_box(text: str, box: Any, score: float) -> dict[str, Any]:
    points = [[float(point[0]), float(point[1])] for point in box]
    xs = [point[0] for point in points]
    ys = [point[1] for point in points]
    return {
        "text": str(text),
        "bbox": [min(xs), min(ys), max(xs), max(ys)],
        "score": float(score),
    }


def ocr_image(path: Path) -> list[dict[str, Any]]:
    engine = _engine()
    result = engine(str(path))
    txts = getattr(result, "txts", None) or ()
    boxes = getattr(result, "boxes", None)
    scores = getattr(result, "scores", None) or ()
    if boxes is None:
        return []
    lines = []
    for index, text in enumerate(txts):
        box = boxes[index]
        score = scores[index] if index < len(scores) else 0.0
        lines.append(_line_from_box(str(text), box, float(score)))
    return lines


def _page_lines(page: Any) -> list[dict[str, Any]]:
    lines: list[dict[str, Any]] = []
    data = page.get_text("dict")
    for block in data.get("blocks", []):
        if block.get("type") != 0:
            continue
        for line in block.get("lines", []):
            text = "".join(span.get("text", "") for span in line.get("spans", [])).strip()
            if not text:
                continue
            bbox = line.get("bbox") or [0, 0, 0, 0]
            lines.append(
                {
                    "text": text,
                    "bbox": [float(value) for value in bbox],
                    "score": 1.0,
                }
            )
    return lines


def extract_pages(
    path: Path,
    *,
    ocr_mode: str = "auto",
    dpi: int = 250,
    max_pages: int = 50,
) -> list[dict[str, Any]]:
    suffix = path.suffix.lower()
    if suffix in {".png", ".jpg", ".jpeg", ".bmp", ".tif", ".tiff"}:
        if ocr_mode == "text_layer_only":
            raise ValueError("图片没有文本层；请用 auto/force_ocr")
        if not ocr_available():
            raise ValueError("本地 OCR 不可用：未安装 rapidocr")
        lines = ocr_image(path)
        return [{"page": 1, "method": "ocr", "text": "\n".join(item["text"] for item in lines), "lines": lines}]
    if suffix != ".pdf":
        raise ValueError(f"不支持的合同格式：{suffix}（支持 PDF/PNG/JPG）")

    document = pymupdf.open(path)
    try:
        if document.page_count > max_pages:
            raise ValueError(f"页数 {document.page_count} 超过上限 {max_pages}")
        pages: list[dict[str, Any]] = []
        with tempfile.TemporaryDirectory(prefix="contract-ocr-") as tmp:
            tmp_dir = Path(tmp)
            for page_index in range(document.page_count):
                page = document.load_page(page_index)
                text = page.get_text("text") or ""
                use_text = ocr_mode != "force_ocr" and len(text.strip()) >= TEXT_MIN_CHARS
                if ocr_mode == "text_layer_only" and not use_text:
                    raise ValueError(f"第 {page_index + 1} 页没有足够文本层；请用 auto/force_ocr")
                if use_text:
                    lines = _page_lines(page)
                    pages.append({"page": page_index + 1, "method": "text", "text": text, "lines": lines})
                    continue
                if not ocr_available():
                    raise ValueError(f"第 {page_index + 1} 页需要 OCR，但未安装 rapidocr")
                pixmap = page.get_pixmap(dpi=dpi)
                image_path = tmp_dir / f"page-{page_index + 1}.png"
                pixmap.save(str(image_path))
                lines = ocr_image(image_path)
                pages.append(
                    {
                        "page": page_index + 1,
                        "method": "ocr",
                        "text": "\n".join(item["text"] for item in lines),
                        "lines": lines,
                    }
                )
        return pages
    finally:
        document.close()
