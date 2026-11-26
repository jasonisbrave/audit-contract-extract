from __future__ import annotations

import json
import re
from datetime import datetime
from pathlib import Path
from typing import Any

import pandas as pd

from . import __version__
from .io import write_result
from .ocr import extract_pages, ocr_available

TOOL_ID = "contract-extract"
TOOL_NAME = "借款合同关键信息提取"

PARAMS: list[dict[str, Any]] = [
    {"name": "schema", "label": "字段方案", "desc": "当前支持 loan_contract_v1", "type": "enum", "options": ["loan_contract_v1"], "required": False},
    {"name": "ocr_mode", "label": "OCR 模式", "desc": "auto=文本层优先；text_layer_only=只读文本层；force_ocr=强制 OCR", "type": "enum", "options": ["auto", "text_layer_only", "force_ocr"], "required": False},
    {"name": "ocr_provider", "label": "OCR Provider", "desc": "当前支持 rapidocr；预留 umiocr/paddleocr", "type": "enum", "options": ["rapidocr"], "required": False},
    {"name": "dpi", "label": "渲染 DPI", "desc": "扫描件渲染分辨率，默认 250", "type": "integer", "required": False},
    {"name": "max_pages", "label": "最大页数", "desc": "默认 50", "type": "integer", "required": False},
    {"name": "min_confidence", "label": "低置信度阈值", "desc": "默认 0.6；低于此值标红", "type": "number", "required": False},
]

REQUIRED = ("borrower", "lender", "amount_numeric", "annual_rate", "start_date", "end_date")

SIMPLE_FIELDS: list[dict[str, Any]] = [
    {
        "key": "borrower",
        "label": "借款人",
        "patterns": [r"借款人(?:（甲方）|\(甲方\))?[：:\s]*([^\n，,。；;]{2,60})"],
        "required": True,
    },
    {
        "key": "lender",
        "label": "出借人/贷款人",
        "patterns": [r"(?:贷款人|出借人)(?:（乙方）|\(乙方\))?[：:\s]*([^\n，,。；;]{2,60})"],
        "required": True,
    },
    {
        "key": "contract_no",
        "label": "合同编号",
        "patterns": [r"(?:合同编号|合同号|编号)[：:\s]*([A-Za-z0-9\-_/（）()]{3,40})"],
        "required": False,
    },
    {
        "key": "annual_rate",
        "label": "年利率",
        "patterns": [r"(?:年利率|利率)[：:\s]*([0-9]+(?:\.[0-9]+)?)\s*%"],
        "required": True,
    },
    {
        "key": "term_text",
        "label": "借款期限",
        "patterns": [r"(?:借款期限|期限)[：:\s]*([^\n]{2,60})"],
        "required": False,
    },
    {
        "key": "purpose",
        "label": "借款用途",
        "patterns": [r"(?:借款用途|用途)[：:\s]*([^\n]{1,80})"],
        "required": False,
    },
    {
        "key": "guarantee_type",
        "label": "担保方式",
        "patterns": [r"(?:担保方式|担保)[：:\s]*(保证|抵押|质押|连带责任保证|一般保证)"],
        "required": False,
    },
    {
        "key": "guarantor",
        "label": "担保人/保证人",
        "patterns": [r"(?:担保人|保证人)[：:\s]*([^\n，,。；;]{2,60})"],
        "required": False,
    },
    {
        "key": "sign_date",
        "label": "签订日期",
        "patterns": [r"(?:签订日期|签署日期|签订时间)[：:\s]*(\d{4}年\d{1,2}月\d{1,2}日|\d{4}[-/]\d{1,2}[-/]\d{1,2})"],
        "required": False,
    },
]


def _normalize_date(value: str) -> str:
    text = value.strip()
    match = re.match(r"(\d{4})年(\d{1,2})月(\d{1,2})日", text)
    if match:
        return f"{int(match.group(1)):04d}-{int(match.group(2)):02d}-{int(match.group(3)):02d}"
    match = re.match(r"(\d{4})[-/](\d{1,2})[-/](\d{1,2})", text)
    if match:
        return f"{int(match.group(1)):04d}-{int(match.group(2)):02d}-{int(match.group(3)):02d}"
    return text


def _bbox_for(page: dict[str, Any], needle: str) -> list[float] | None:
    for line in page.get("lines", []):
        if needle and needle in line.get("text", ""):
            return line.get("bbox")
    return None


def _snippet(page: dict[str, Any], match: re.Match[str]) -> str:
    text = page.get("text", "")
    value = match.group(0)
    for line in page.get("lines", []):
        if value and value.splitlines()[0] in line.get("text", ""):
            return line.get("text", "")[:300]
    start = max(0, match.start() - 40)
    end = min(len(text), match.end() + 80)
    return text[start:end].replace("\n", " ")[:300]


def _simple(pages: list[dict[str, Any]], definition: dict[str, Any]) -> dict[str, Any] | None:
    for page in pages:
        for pattern in definition["patterns"]:
            match = re.search(pattern, page.get("text", ""), re.MULTILINE)
            if not match:
                continue
            value = match.group(1).strip()
            value = _normalize_date(value) if definition["key"] in {"sign_date", "start_date", "end_date"} else value
            return {
                "key": definition["key"],
                "label": definition["label"],
                "value": value,
                "confidence": 0.9,
                "page": page["page"],
                "bbox": _bbox_for(page, value),
                "snippet": _snippet(page, match),
                "required": definition.get("required", False),
            }
    return None


def _amount(pages: list[dict[str, Any]]) -> tuple[dict[str, Any] | None, dict[str, Any] | None]:
    numeric = None
    text_value = None
    patterns: list[tuple[str, int | None]] = [
        (
            r"(?:借款金额|合同金额|金额)[：:\s]*(?:人民币)?\s*[（(]?\s*[￥¥]?\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)\s*(亿元|万元|元)?",
            2,
        ),
        (r"[￥¥]\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)", None),
        (r"人民币\s*([0-9][0-9,，]*(?:\.[0-9]{1,2})?)\s*(亿元|万元|元)", 2),
    ]
    for page in pages:
        text = page.get("text", "")
        if numeric is None:
            for pattern, unit_group in patterns:
                match = re.search(pattern, text)
                if not match:
                    continue
                raw = match.group(1).replace(",", "").replace("，", "")
                try:
                    value = float(raw)
                except ValueError:
                    value = 0.0
                unit = (match.group(unit_group) if unit_group else None) or "元"
                if unit == "亿元":
                    value *= 100_000_000
                elif unit == "万元":
                    value *= 10_000
                numeric = {
                    "key": "amount_numeric",
                    "label": "借款金额（小写）",
                    "value": round(value, 2),
                    "confidence": 0.9,
                    "page": page["page"],
                    "bbox": _bbox_for(page, match.group(1)),
                    "snippet": _snippet(page, match),
                    "required": True,
                }
                break
        if text_value is None:
            match = re.search(r"(?:人民币)?\s*([壹贰叁肆伍陆柒捌玖拾佰仟万亿元圆角分整零]{4,})", text)
            if match:
                text_value = {
                    "key": "amount_text",
                    "label": "借款金额（大写）",
                    "value": match.group(1),
                    "confidence": 0.8,
                    "page": page["page"],
                    "bbox": _bbox_for(page, match.group(1)),
                    "snippet": _snippet(page, match),
                    "required": False,
                }
        if numeric and text_value:
            break
    return numeric, text_value


def _dates(pages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    for page in pages:
        match = re.search(
            r"自\s*(\d{4}年\d{1,2}月\d{1,2}日)\s*至\s*(\d{4}年\d{1,2}月\d{1,2}日)",
            page.get("text", ""),
        )
        if match:
            start, end = _normalize_date(match.group(1)), _normalize_date(match.group(2))
            return [
                {"key": "start_date", "label": "借款起始日", "value": start, "confidence": 0.9, "page": page["page"], "bbox": _bbox_for(page, match.group(1)), "snippet": _snippet(page, match), "required": True},
                {"key": "end_date", "label": "借款到期日", "value": end, "confidence": 0.9, "page": page["page"], "bbox": _bbox_for(page, match.group(2)), "snippet": _snippet(page, match), "required": True},
            ]
    return []


def extract_fields(pages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    fields: list[dict[str, Any]] = []
    numeric, amount_text = _amount(pages)
    if numeric:
        fields.append(numeric)
    if amount_text:
        fields.append(amount_text)
    fields.extend(_dates(pages))
    for definition in SIMPLE_FIELDS:
        record = _simple(pages, definition)
        if record:
            fields.append(record)
    fields.append(
        {
            "key": "seal_status",
            "label": "签章状态",
            "value": "待人工确认",
            "confidence": 0.0,
            "page": None,
            "bbox": None,
            "snippet": "OCR/文本层无法可靠判断印章，请人工查看原件",
            "required": False,
        }
    )
    return fields


def _sheets(payload: dict[str, Any]) -> dict[str, pd.DataFrame]:
    meta = pd.DataFrame(
        [
            {"项目": "工具", "值": f"{TOOL_NAME} ({TOOL_ID}) v{__version__}"},
            {"项目": "生成时间", "值": payload.get("generated_at", "")},
            {"项目": "参数", "值": json.dumps(payload.get("params") or {}, ensure_ascii=False)},
            {"项目": "源文件", "值": json.dumps(payload.get("inputs") or [], ensure_ascii=False)},
            {"项目": "状态", "值": payload.get("status", "")},
        ]
    )
    fields = pd.DataFrame(payload["fields"])
    if fields.empty:
        fields = pd.DataFrame(columns=["key", "label", "value", "confidence", "page", "bbox", "snippet", "required"])
    pages = pd.DataFrame(
        [
            {"page": page["page"], "method": page["method"], "chars": len(page.get("text", "")), "text": page.get("text", "")[:2000]}
            for page in payload["pages"]
        ]
    )
    missing = pd.DataFrame(
        [{"缺失字段": item["key"], "名称": item["label"], "必需": item["required"]} for item in payload["missing"]]
    )
    if missing.empty:
        missing = pd.DataFrame(columns=["缺失字段", "名称", "必需"])
    return {"说明": meta, "字段": fields, "页面文本": pages, "未识别": missing}


def run(job: dict[str, Any]) -> dict[str, Any]:
    params = dict(job.get("params") or {})
    inputs = list(job.get("inputs") or [])
    contract_input = next((item for item in inputs if item.get("kind") == "contract_file"), None)
    if not contract_input:
        raise ValueError("job.inputs 需要 contract_file 输入")
    path = Path(str(contract_input["path"]))
    schema = str(params.get("schema") or "loan_contract_v1")
    if schema != "loan_contract_v1":
        raise ValueError(f"暂不支持字段方案：{schema}")
    provider = str(params.get("ocr_provider") or "rapidocr")
    if provider != "rapidocr":
        raise ValueError(f"暂不支持 OCR Provider：{provider}")

    pages = extract_pages(
        path,
        ocr_mode=str(params.get("ocr_mode") or "auto"),
        dpi=int(params.get("dpi") or 250),
        max_pages=int(params.get("max_pages") or 50),
    )
    fields = extract_fields(pages)
    found = {field["key"] for field in fields if field.get("value") not in (None, "", "待人工确认")}
    missing = [
        {"key": key, "label": next((field["label"] for field in fields if field["key"] == key), key), "required": key in REQUIRED}
        for key in REQUIRED
        if key not in found
    ]
    status = "success" if not missing else "partial"
    payload = {
        "job_id": job.get("job_id", ""),
        "tool": TOOL_ID,
        "tool_version": __version__,
        "generated_at": datetime.now().astimezone().isoformat(timespec="seconds"),
        "status": status,
        "inputs": inputs,
        "params": params,
        "pages": pages,
        "fields": fields,
        "missing": missing,
        "summary": {
            "schema": schema,
            "pages": len(pages),
            "text_pages": sum(1 for page in pages if page["method"] == "text"),
            "ocr_pages": sum(1 for page in pages if page["method"] == "ocr"),
            "fields_found": len(found),
            "required_total": len(REQUIRED),
            "required_missing": len(missing),
            "ocr_available": ocr_available(),
        },
        "outputs": [],
    }
    out_dir = Path(str(job.get("out_dir") or "."))
    write_result(out_dir, payload, _sheets(payload))
    return {
        "status": status,
        "summary": payload["summary"],
        "result_path": str(out_dir / "result.json"),
        "outputs": payload["outputs"],
    }


def selfcheck() -> dict[str, Any]:
    checks: list[dict[str, Any]] = []
    try:
        import pymupdf  # noqa: F401

        checks.append({"name": "pymupdf", "ok": True})
    except Exception as exc:  # noqa: BLE001
        checks.append({"name": "pymupdf", "ok": False, "error": str(exc)})
    checks.append({"name": "rapidocr", "ok": ocr_available(), "optional": True})
    sample_pages = [
        {
            "page": 1,
            "method": "text",
            "text": (
                "借款合同\n"
                "借款人（甲方）：杭州晨曦科技有限公司\n"
                "贷款人（乙方）：中国工商银行杭州分行\n"
                "借款金额：人民币壹仟万元整（￥10,000,000.00）\n"
                "年利率：4.35%\n"
                "借款期限：自2025年1月1日至2026年12月31日\n"
            ),
            "lines": [],
        }
    ]
    fields = {field["key"]: field["value"] for field in extract_fields(sample_pages)}
    ok = (
        fields.get("borrower") == "杭州晨曦科技有限公司"
        and fields.get("lender") == "中国工商银行杭州分行"
        and fields.get("amount_numeric") == 10_000_000.0
        and fields.get("annual_rate") == "4.35"
        and fields.get("start_date") == "2025-01-01"
    )
    checks.append({"name": "field_sample", "ok": ok, "fields": fields})
    return {"ok": all(item["ok"] for item in checks if not item.get("optional")), "checks": checks}


def describe() -> dict[str, Any]:
    return {
        "id": TOOL_ID,
        "name": TOOL_NAME,
        "version": __version__,
        "input_kinds": ["contract_file"],
        "params": PARAMS,
        "outputs": ["result.xlsx", "result.json"],
        "network": "none",
        "ocr_available": ocr_available(),
    }
