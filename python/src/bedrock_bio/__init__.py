from importlib.metadata import version as _version

from ._open import context, query

__version__ = _version("bedrock-bio")
__all__ = ["context", "query"]
