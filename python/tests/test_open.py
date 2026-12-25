import pytest

import bedrock_bio as bb
from bedrock_bio import _native


def test_open_configuration():
    extensions, attach = _native.setup_sql()
    assert "LOAD iceberg" in extensions
    assert "https://open.bedrock.bio" in attach
    assert "READ_ONLY" in attach
    assert "enable_global_s3_configuration = false" in attach


def test_open_arguments_before_network():
    with pytest.raises(ValueError, match="Expected open"):
        bb.context("plus")
    with pytest.raises(TypeError, match="SQL string"):
        bb.query(None)
