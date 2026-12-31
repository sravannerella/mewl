import argparse
import hashlib
import re
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


def main():
    parser = argparse.ArgumentParser(description="Build the Windows ZIP and WinGet manifest for a Mewl release.")
    parser.add_argument("version")
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", args.version):
        parser.error("version must have the form MAJOR.MINOR.PATCH")

    version = args.version
    repo = "https://github.com/sravannerella/mewl"
    args.output.mkdir(parents=True, exist_ok=True)
    archive = args.output / f"mewl-{version}-win32-x64.zip"
    with ZipFile(archive, "w", compression=ZIP_DEFLATED) as package:
        package.write(args.binary, arcname="mewl.exe")
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest().upper()

    manifest = args.output / "SravanNerella.Mewl.yaml"
    manifest.write_text(
        f"""# yaml-language-server: $schema=https://aka.ms/winget-manifest.singleton.1.10.0.schema.json
PackageIdentifier: SravanNerella.Mewl
PackageVersion: "{version}"
PackageLocale: en-US
Publisher: Sravan Nerella
PublisherUrl: https://github.com/sravannerella
PackageName: Mewl
PackageUrl: {repo}
License: All rights reserved
ShortDescription: Validate Mewl YAML and generate Mule applications.
ReleaseNotesUrl: {repo}/releases/tag/v{version}
Installers:
  - Architecture: x64
    InstallerType: zip
    NestedInstallerType: portable
    NestedInstallerFiles:
      - RelativeFilePath: mewl.exe
        PortableCommandAlias: mewl
    InstallerUrl: {repo}/releases/download/v{version}/{archive.name}
    InstallerSha256: {checksum}
ManifestType: singleton
ManifestVersion: 1.10.0
""",
        encoding="utf-8",
    )


if __name__ == "__main__":
    main()
