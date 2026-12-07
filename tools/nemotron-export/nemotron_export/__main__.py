"""`nemotron-export export`, `check`, `sweep` and `publish`, as the README says."""

import argparse
import pathlib

from . import checkpoint

PRECISIONS = ["fp32", "fp16", "int8"]


def main() -> None:
    parser = argparse.ArgumentParser(prog="nemotron-export", description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    default_out = checkpoint.CACHE / "out"

    export = commands.add_parser("export", help="write the export")
    export.add_argument("--out", type=pathlib.Path, default=default_out)
    export.add_argument("--precisions", default=",".join(PRECISIONS))
    export.add_argument("--transducer-dtype", choices=["float16", "float32"], default="float16")

    check = commands.add_parser("check", help="compare the export with NeMo")
    check.add_argument("--out", type=pathlib.Path, default=default_out)
    check.add_argument("--clips", type=pathlib.Path, default=checkpoint.CACHE / "clips")
    check.add_argument("--precisions", default=",".join(PRECISIONS))
    check.add_argument("--fleurs", type=int, default=0, help="clips of each FLEURS language to score, 0 for none")

    sweep = commands.add_parser("sweep", help="write the log-mel fixture the app's tests compare with")
    sweep.add_argument(
        "--out", type=pathlib.Path, default=None, help="the folder, crates/model-asr-nemotron/src/sweep unless given"
    )

    publish = commands.add_parser("publish", help="upload what Windows and Linux download to Hugging Face")
    publish.add_argument("--out", type=pathlib.Path, default=default_out)
    publish.add_argument("--repository", default="getroundhouse/nemotron-labs-unified-asr-0.6b")

    args = parser.parse_args()
    if args.command == "export":
        from .export import export as run

        run(args.out, args.precisions.split(","), args.transducer_dtype)
    elif args.command == "check":
        from .check import check as run

        run(args.out, args.clips, args.precisions.split(","), args.fleurs)
    elif args.command == "sweep":
        from .sweep import FOLDER, write

        write(args.out or FOLDER)
    else:
        from .publish import publish as run

        run(args.out, args.repository)


if __name__ == "__main__":
    main()
