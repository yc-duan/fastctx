"""Replace and verify the two executable paths in a private restart drill."""
import hashlib
import os
from pathlib import Path
import shutil
import sys


def stage(source, target):
    """Finish copying while the previous node still owns the endpoint."""
    incoming = target.with_name(f"{target.name}.incoming")
    shutil.copy2(source, incoming)
    incoming.chmod(0o755)
    return incoming


def publish(incoming, target, generation):
    """Leave a running image mapped while replacing the next launch."""
    try:
        os.replace(incoming, target)
    except PermissionError:
        if os.name != "nt" or not target.exists():
            raise
        # Windows can deny replacing a mapped file but allow renaming it.
        os.replace(target, target.with_name(f"{target.name}.aside-{generation}"))
        os.replace(incoming, target)


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as image:
        for block in iter(lambda: image.read(1024 * 1024), b""):
            sha.update(block)
    return sha.digest()


def verify(node, program, source):
    """Check the running Linux image, or the selected file on other systems."""
    selected = Path(f"/proc/{node.pid}/exe") if sys.platform == "linux" else program
    actual = digest(selected)
    if actual != digest(source):
        raise RuntimeError(f"the node for {source} still runs a different build")
    return actual.hex()[:16]
