#!/usr/bin/env python3
"""Validate Fling's Android plugin manifest without an Android SDK.

Checks (all static):
  * the manifest is well-formed XML with the `android` namespace;
  * every permission Fling needs is declared, and none that it must not have;
  * the foreground transfer service declares `dataSync` (required on API 34+);
  * the share activity is exported and handles both SEND and SEND_MULTIPLE;
  * every `@string/...` referenced by the manifest exists in res/values.

Exit code 0 on success, 1 with a list of problems otherwise.
"""

from __future__ import annotations

import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ANDROID = "{http://schemas.android.com/apk/res/android}"
REPO_ROOT = Path(__file__).resolve().parent.parent
PLUGIN_DIR = REPO_ROOT / "plugins" / "android"
MANIFEST = PLUGIN_DIR / "src" / "main" / "AndroidManifest.xml"
VALUES_DIR = PLUGIN_DIR / "src" / "main" / "res" / "values"

REQUIRED_PERMISSIONS = {
    "android.permission.INTERNET",
    "android.permission.ACCESS_NETWORK_STATE",
    "android.permission.ACCESS_WIFI_STATE",
    "android.permission.CHANGE_WIFI_STATE",
    "android.permission.ACCESS_FINE_LOCATION",
    "android.permission.NEARBY_WIFI_DEVICES",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
    "android.permission.POST_NOTIFICATIONS",
    "android.permission.READ_MEDIA_IMAGES",
    "android.permission.READ_MEDIA_VIDEO",
    "android.permission.READ_MEDIA_AUDIO",
    "android.permission.READ_EXTERNAL_STORAGE",
}

# Permissions Fling promises never to request (see PRIVACY.md).
FORBIDDEN_PERMISSIONS = {
    "android.permission.ACCESS_BACKGROUND_LOCATION",
    "android.permission.READ_CONTACTS",
    "android.permission.READ_SMS",
    "android.permission.RECEIVE_SMS",
    "android.permission.CAMERA",
    "android.permission.RECORD_AUDIO",
    "android.permission.CALL_PHONE",
    "android.permission.READ_CALL_LOG",
    "android.permission.REQUEST_INSTALL_PACKAGES",
    "android.permission.SYSTEM_ALERT_WINDOW",
}


def fail(problems: list[str], message: str) -> None:
    problems.append(message)


def main() -> int:
    problems: list[str] = []
    if not MANIFEST.exists():
        print(f"error: missing {MANIFEST}", file=sys.stderr)
        return 1
    try:
        root = ET.parse(MANIFEST).getroot()
    except ET.ParseError as err:
        print(f"error: manifest is not valid XML: {err}", file=sys.stderr)
        return 1

    permissions = {
        node.get(f"{ANDROID}name", "")
        for node in root.findall("uses-permission")
    }
    missing = REQUIRED_PERMISSIONS - permissions
    if missing:
        fail(problems, "missing permissions: " + ", ".join(sorted(missing)))
    forbidden = FORBIDDEN_PERMISSIONS & permissions
    if forbidden:
        fail(problems, "forbidden permissions present: " + ", ".join(sorted(forbidden)))

    with_max_sdk = {
        node.get(f"{ANDROID}name", "")
        for node in root.findall("uses-permission")
        if node.get(f"{ANDROID}maxSdkVersion")
    }
    if "android.permission.READ_EXTERNAL_STORAGE" not in with_max_sdk:
        fail(problems, "READ_EXTERNAL_STORAGE must be capped with android:maxSdkVersion=32")

    application = root.find("application")
    if application is None:
        fail(problems, "manifest has no <application> element")
    else:
        services = {
            node.get(f"{ANDROID}name", ""): node
            for node in application.findall("service")
        }
        transfer = services.get(".TransferService")
        if transfer is None:
            fail(problems, "TransferService is not declared")
        else:
            if transfer.get(f"{ANDROID}foregroundServiceType") != "dataSync":
                fail(problems, "TransferService must use foregroundServiceType=dataSync")
            if transfer.get(f"{ANDROID}exported") != "false":
                fail(problems, "TransferService must not be exported")

        share = {
            node.get(f"{ANDROID}name", ""): node
            for node in application.findall("activity")
        }.get(".ShareActivity")
        if share is None:
            fail(problems, "ShareActivity is not declared")
        else:
            if share.get(f"{ANDROID}exported") != "true":
                fail(problems, "ShareActivity must be exported to receive shares")
            actions = {
                action.get(f"{ANDROID}name", "")
                for intent in share.findall("intent-filter")
                for action in intent.findall("action")
            }
            for needed in ("android.intent.action.SEND", "android.intent.action.SEND_MULTIPLE"):
                if needed not in actions:
                    fail(problems, f"ShareActivity is missing {needed}")

    strings: set[str] = set()
    for values_file in VALUES_DIR.glob("*.xml"):
        try:
            for node in ET.parse(values_file).getroot().findall("string"):
                name = node.get("name")
                if name:
                    strings.add(name)
        except ET.ParseError as err:
            fail(problems, f"{values_file.name} is not valid XML: {err}")

    referenced = set()
    for node in root.iter():
        for value in node.attrib.values():
            if value.startswith("@string/"):
                referenced.add(value.removeprefix("@string/"))
    for name in sorted(referenced - strings):
        fail(problems, f"manifest references missing string resource @string/{name}")

    if problems:
        print(f"{len(problems)} problem(s) in {MANIFEST.relative_to(REPO_ROOT)}:")
        for problem in problems:
            print(f"  - {problem}")
        return 1

    print(f"OK: {MANIFEST.relative_to(REPO_ROOT)}")
    print(f"  permissions: {len(permissions)} declared, all required ones present")
    print("  TransferService: dataSync foreground service, not exported")
    print("  ShareActivity: exported, handles SEND and SEND_MULTIPLE")
    print(f"  string resources: {len(referenced)} referenced, all defined")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
