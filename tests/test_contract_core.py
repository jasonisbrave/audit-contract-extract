from __future__ import annotations

import json
from pathlib import Path

import pymupdf
import pytest

from contract_plugin.core import extract_fields, run
from contract_plugin.ocr import extract_pages


SAMPLE = """借款合同
借款人（甲方）：杭州晨曦科技有限公司
贷款人（乙方）：中国工商银行杭州分行
借款金额：人民币壹仟万元整（￥10,000,000.00）
年利率：4.35%
借款期限：自2025年1月1日至2026年12月31日
借款用途：日常经营周转
"""


def make_pdf(path: Path) -> None:
    document = pymupdf.open()
    page = document.new_page()
    y = 72
    for line in SAMPLE.splitlines():
        page.insert_text((72, y), line, fontname="china-s", fontsize=11)
        y += 22
    document.save(path)
    document.close()


def test_extract_fields_from_text():
    pages = [{"page": 1, "method": "text", "text": SAMPLE, "lines": []}]
    fields = {item["key"]: item["value"] for item in extract_fields(pages)}
    assert fields["borrower"] == "杭州晨曦科技有限公司"
    assert fields["lender"] == "中国工商银行杭州分行"
    assert fields["amount_numeric"] == 10_000_000.0
    assert fields["amount_text"] == "壹仟万元整"
    assert fields["annual_rate"] == "4.35"
    assert fields["start_date"] == "2025-01-01"
    assert fields["end_date"] == "2026-12-31"
    assert fields["purpose"] == "日常经营周转"


def test_text_layer_pdf_end_to_end(tmp_path: Path):
    pdf = tmp_path / "loan.pdf"
    make_pdf(pdf)
    pages = extract_pages(pdf, ocr_mode="text_layer_only")
    assert len(pages) == 1
    assert pages[0]["method"] == "text"
    assert "杭州晨曦科技有限公司" in pages[0]["text"]

    result = run(
        {
            "job_id": "test-contract",
            "inputs": [{"kind": "contract_file", "path": str(pdf)}],
            "params": {"ocr_mode": "text_layer_only"},
            "out_dir": str(tmp_path / "out"),
        }
    )
    assert result["status"] == "success"
    assert (tmp_path / "out" / "result.xlsx").is_file()
    payload = json.loads((tmp_path / "out" / "result.json").read_text(encoding="utf-8"))
    fields = {item["key"]: item["value"] for item in payload["fields"]}
    assert fields["amount_numeric"] == 10_000_000.0
    assert payload["summary"]["text_pages"] == 1
    assert payload["summary"]["ocr_pages"] == 0


def test_scanned_image_with_rapidocr(tmp_path: Path):
    pytest.importorskip("rapidocr")
    from PIL import Image, ImageDraw, ImageFont

    font_path = Path(r"C:\Windows\Fonts\simsun.ttc")
    if not font_path.is_file():
        pytest.skip("simsun font not available")
    image = Image.new("RGB", (1400, 360), "white")
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(font_path), 30)
    for index, line in enumerate(SAMPLE.splitlines()):
        draw.text((30, 20 + index * 40), line, fill="black", font=font)
    image_path = tmp_path / "loan.png"
    image.save(image_path)

    result = run(
        {
            "job_id": "test-contract-ocr",
            "inputs": [{"kind": "contract_file", "path": str(image_path)}],
            "params": {"ocr_mode": "force_ocr"},
            "out_dir": str(tmp_path / "ocr-out"),
        }
    )
    payload = json.loads((tmp_path / "ocr-out" / "result.json").read_text(encoding="utf-8"))
    fields = {item["key"]: item["value"] for item in payload["fields"]}
    assert fields["borrower"] == "杭州晨曦科技有限公司"
    assert fields["amount_numeric"] == 10_000_000.0
    assert payload["summary"]["ocr_pages"] == 1
