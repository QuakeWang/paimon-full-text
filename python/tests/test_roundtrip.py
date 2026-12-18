# Licensed to the Apache Software Foundation (ASF) under one
# or more contributor license agreements.  See the NOTICE file
# distributed with this work for additional information
# regarding copyright ownership.  The ASF licenses this file
# to you under the Apache License, Version 2.0 (the
# "License"); you may not use this file except in compliance
# with the License.  You may obtain a copy of the License at
#
#   http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing,
# software distributed under the License is distributed on an
# "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
# KIND, either express or implied.  See the License for the
# specific language governing permissions and limitations
# under the License.

from io import BytesIO
import struct

import pytest

from paimon_ftindex import (
    FullTextIndexReader,
    FullTextIndexWriter,
)


class BytesInput:
    def __init__(self, data):
        self._data = data

    def pread(self, pos, length):
        return self._data[pos:pos + length]


def test_python_round_trip():
    output = BytesIO()
    with FullTextIndexWriter() as writer:
        writer.add_document(1, "Apache Paimon full text")
        writer.add_document(2, "Rust Tantivy search")
        writer.write(output)

    with FullTextIndexReader(BytesInput(output.getvalue())) as reader:
        metrics = reader.read_metrics()
        assert metrics.pread_calls >= 2
        assert metrics.pread_bytes > 16
        reader.prewarm()
        after_prewarm = reader.read_metrics()
        assert after_prewarm.pread_calls > metrics.pread_calls
        row_ids, scores = reader.search(match_query("paimon"), limit=10)
        after_search = reader.read_metrics()

    assert row_ids == [1]
    assert scores[0] > 0
    assert after_search.pread_calls >= after_prewarm.pread_calls
    assert after_search.cache_misses >= metrics.cache_misses


@pytest.mark.filterwarnings("error::pytest.PytestUnraisableExceptionWarning")
def test_conflicting_build_options_fail_cleanly():
    with pytest.raises(RuntimeError, match=r"build\.writer-threads.*conflict"):
        FullTextIndexWriter(
            {
                "build.writer-threads": "1",
                "fulltext.build.writer_threads": "2",
            }
        )


def test_python_search_with_roaring_filter():
    output = BytesIO()
    allowed_id = (1 << 33) + 2
    with FullTextIndexWriter() as writer:
        writer.add_document(1, "Apache Paimon full text")
        writer.add_document(allowed_id, "Paimon filtered row")
        writer.write(output)

    filter_bytes = _roaring_treemap_bytes([allowed_id])
    with FullTextIndexReader(BytesInput(output.getvalue())) as reader:
        row_ids, scores = reader.search(
            match_query("paimon"), limit=10, filter_bytes=filter_bytes
        )

    assert row_ids == [allowed_id]
    assert scores[0] > 0


def test_python_multi_field_round_trip():
    output = BytesIO()
    with FullTextIndexWriter({"text-fields": "title,body"}) as writer:
        writer.add_document_fields(
            1,
            {
                "title": "Apache Paimon",
                "body": "lake storage",
            },
        )
        writer.add_document_fields(
            2,
            {
                "title": "Tantivy",
                "body": "Rust search engine",
            },
        )
        writer.write(output)

    with FullTextIndexReader(BytesInput(output.getvalue())) as reader:
        row_ids, scores = reader.search(match_query("paimon"), limit=10)

    assert row_ids == [1]
    assert scores[0] > 0


def _roaring_treemap_bytes(ids):
    bitmaps = {}
    for value in sorted(set(ids)):
        high = value >> 32
        low = value & 0xFFFFFFFF
        bitmaps.setdefault(high, []).append(low)

    out = bytearray(struct.pack("<Q", len(bitmaps)))
    for high, values in bitmaps.items():
        out.extend(struct.pack("<I", high))
        out.extend(_roaring_bitmap_bytes(values))
    return bytes(out)


def _roaring_bitmap_bytes(values):
    containers = {}
    for value in values:
        key = value >> 16
        low = value & 0xFFFF
        containers.setdefault(key, []).append(low)

    out = bytearray(struct.pack("<II", 12346, len(containers)))
    descriptions = bytearray()
    offsets = bytearray()
    payload = bytearray()
    offset = 8 + len(containers) * 8
    for key, lows in containers.items():
        lows = sorted(set(lows))
        if len(lows) > 4096:
            raise ValueError("test helper only supports array containers")
        descriptions.extend(struct.pack("<HH", key, len(lows) - 1))
        offsets.extend(struct.pack("<I", offset))
        values_bytes = struct.pack("<" + "H" * len(lows), *lows)
        payload.extend(values_bytes)
        offset += len(values_bytes)
    return bytes(out + descriptions + offsets + payload)


def match_query(terms):
    return '{"match":{"query":"' + terms + '"}}'
