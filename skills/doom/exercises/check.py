#!/usr/bin/env python3
"""Checks solutions of the exercises: python3 check.py FOLDER [--doom COMMAND]

FOLDER has one folder with a main.doom for each exercise that was tried. The program is copied next to the tests
of the exercise into a new folder, so nothing that was handed in can change the tests.
"""
import argparse, json, pathlib, shutil, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
EXERCISES = sorted(p.parent.name for p in HERE.glob("*/check_test.doom"))


def doom(command, folder, *args):
    done = subprocess.run([command, *args, "--json"], cwd=folder, capture_output=True, encoding="utf-8")
    try:
        return json.loads(done.stdout)
    except ValueError:
        sys.exit(done.stderr or "doom gave no answer")


def wrong(command, exercise, solution):
    """What is wrong with a solution, one text for each thing."""
    with tempfile.TemporaryDirectory() as folder:
        for file in solution.glob("*.doom"):
            if not file.name.endswith("_test.doom"):
                shutil.copy(file, folder)
        shutil.copy(HERE / exercise / "check_test.doom", folder)
        shown = lambda f: f"{f.get('file')}:{f.get('line')}: {f.get('code')}: {f['message']}"
        checked = doom(command, folder, "check", "main.doom")
        if not checked["ok"]:
            return [shown(f) for f in checked["findings"]]
        tested = doom(command, folder, "test", "check_test.doom")
        failed = [t for t in tested.get("tests", []) + tested.get("contracts", []) if not t["ok"]]
        found = [shown(f) for f in tested["findings"]] + [f"{t['name']}: {t['message']}" for t in failed]
        if exercise == "contracts":
            proofs = doom(command, folder, "prove", "main.doom")["proofs"]
            kinds = {p["kind"] for p in proofs}
            found += [f"line {p['line']}: {p['kind']} {p['what']} is not proved" for p in proofs if p["found"] != "proved"]
            found += [f"there is no '{kind}'" for kind in ("requires", "ensures") if kind not in kinds]
        return found


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=pathlib.Path)
    parser.add_argument("--doom", default="doom", help="the command to use")
    args = parser.parse_args()
    command = shutil.which(args.doom)
    if not command:
        sys.exit(f"there is no command {args.doom}; name it with --doom")
    # The programs run in other folders.
    command = str(pathlib.Path(command).resolve())
    folder = args.folder if args.folder.is_dir() else HERE / args.folder
    tried = [e for e in EXERCISES if (folder / e / "main.doom").is_file()]
    if not tried:
        sys.exit(f"{args.folder} has none of {', '.join(EXERCISES)} with a main.doom")
    bad = 0
    for exercise in tried:
        found = wrong(command, exercise, folder / exercise)
        bad += bool(found)
        print(f"{'WRONG' if found else 'right'}  {exercise}")
        for line in found:
            print(f"       {line}")
    sys.exit(bad > 0)


if __name__ == "__main__":
    main()
