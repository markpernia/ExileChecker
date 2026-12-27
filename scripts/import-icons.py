"""Import a local poe2_item_icons export into ExileChecker's PNG directory."""
from collections import defaultdict
from pathlib import Path
from io import BytesIO
import csv
import re
import sys

root = Path(__file__).resolve().parents[1]
sys.path.append(str(root / "target" / "fixture-tools"))
from PIL import Image

source = (root / "poe2_item_icons").resolve()
icons = root / "icons"

# Representative base types only. Never use these examples for pricing.
equipment = {
    "Amulet": "Stellar Amulet", "Belt": "Heavy Belt",
    "Body Armour": "Runemastered Steel Plate", "Boots": "Featherweight Boots",
    "Bow": "Heavy Bow", "Crossbow": "Desolate Crossbow", "Focus": "Antler Focus",
    "Gloves": "Ornate Gauntlets", "Helmet": "Closed Helm", "Jewellery": "Gold Amulet",
    "One Hand Mace": "Flanged Mace", "Quarterstaff": "Aeonic Quarterstaff",
    "Quiver": "Fire Quiver", "Ring": "Gold Ring", "Sceptre": "Omen Sceptre",
    "Shield": "Omen Crest Shield", "Spear": "Grand Spear", "Staff": "Ashen Staff",
    "Sword": "Commander Sword", "Talisman": "Ashbark Talisman",
    "Two Hand Mace": "Giant Maul", "Wand": "Bone Wand",
}


def key(name):
    # The app shares one base icon across reward levels.
    return re.sub(r" \(Level \d+\)$", "", name.strip()).casefold()


def main():
    matches = defaultdict(set)
    representatives = defaultdict(set)
    with (source / "index.csv").open(encoding="utf-8-sig", newline="") as stream:
        for row in csv.DictReader(stream):
            image = (source / row["file"]).resolve()
            if (image.is_relative_to(source) and image.is_file()
                    and image.suffix.lower() in {".png", ".webp"}):
                matches[key(row["name"])].add(image)
                if row["category"] in {"UniqueAccessories", "UniqueWeapons", "UniqueArmours"}:
                    representatives[row["baseType"]].add(image)
    report = []
    decoded = 0
    for filename in (icons / "item-names.txt").read_text(encoding="utf-8-sig").splitlines():
        if Path(filename).name != filename or not filename.endswith(".png") or ":" in filename:
            raise ValueError("Invalid catalog filename")
        dest = icons / filename
        candidates = matches[key(dest.stem)]
        base = equipment.get(dest.stem.removeprefix("Unique ")) if dest.stem.startswith("Unique ") else None
        if not candidates and base and representatives[base]:
            candidates = {min(representatives[base])}
        if len(candidates) != 1:
            report.append((filename, "ambiguous" if candidates else "missing", ""))
            continue
        image, = candidates
        with Image.open(image, formats=["PNG", "WEBP"]) as im:
            if max(im.size) > 512 or im.n_frames != 1:
                raise ValueError(f"Unsupported icon size or animation in {image}")
            rgba = im.convert("RGBA")
            if not rgba.getbbox():
                raise ValueError(f"Empty icon in {image}")
            if base:
                rgba.thumbnail((128, 128), Image.Resampling.LANCZOS)
            decoded += rgba.width * rgba.height * 4
            png = BytesIO()
            rgba.save(png, format="PNG")
        if png.tell() > 524288 or decoded > 12 * 1024 * 1024:
            raise ValueError("Icon budget exceeded")
        if dest.is_symlink():
            raise ValueError(f"Unexpected link at {dest}")
        if dest.exists():
            status = "unchanged" if dest.read_bytes() == png.getvalue() else "preserved"
        else:
            with dest.open("xb") as out:
                out.write(png.getvalue())
            status = "imported"
        report.append((filename, status, image.relative_to(source).as_posix()))
    (root / "target").mkdir(exist_ok=True)
    with (root / "target/icon-coverage.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(("Catalog icon", "Status", "Source"))
        writer.writerows(report)
    from collections import Counter
    print(dict(Counter(row[1] for row in report)), "decoded bytes", decoded)


if __name__ == "__main__":
    main()
