/*
 * Licensed to the Apache Software Foundation (ASF) under one
 * or more contributor license agreements.  See the NOTICE file
 * distributed with this work for additional information
 * regarding copyright ownership.  The ASF licenses this file
 * to you under the Apache License, Version 2.0 (the
 * "License"); you may not use this file except in compliance
 * with the License.  You may obtain a copy of the License at
 *
 *   http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing,
 * software distributed under the License is distributed on an
 * "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
 * KIND, either express or implied.  See the License for the
 * specific language governing permissions and limitations
 * under the License.
 */

package org.apache.paimon.index.fulltext;

import java.util.Objects;

public final class FullTextIndexReader implements AutoCloseable {

    private long nativePtr;

    public FullTextIndexReader(FullTextIndexInput input) {
        if (input == null) {
            throw new NullPointerException("input");
        }
        this.nativePtr = FullTextNative.openReader(input);
    }

    public FullTextSearchResult search(String query, int limit) {
        if (query == null) {
            throw new NullPointerException("query");
        }
        if (limit <= 0) {
            throw new IllegalArgumentException("search limit must be positive");
        }
        return FullTextNative.search(requireOpen(), query, limit);
    }

    public FullTextSearchResult search(String query, int limit, byte[] roaringFilter) {
        if (query == null) {
            throw new NullPointerException("query");
        }
        if (limit <= 0) {
            throw new IllegalArgumentException("search limit must be positive");
        }
        if (roaringFilter == null) {
            throw new NullPointerException("roaringFilter");
        }
        return FullTextNative.searchWithRoaringFilter(requireOpen(), query, limit, roaringFilter);
    }

    /** All matching row IDs as a portable 64-bit Roaring bitmap. Takes the search JSON DSL. */
    public byte[] filter(String query) {
        return FullTextNative.filter(requireOpen(), Objects.requireNonNull(query, "query"));
    }

    /** Match plain query text against an unindexed value using the writer's analysis options. */
    public static boolean matches(String text, String query, boolean all, String options) {
        return FullTextNative.matches(
                Objects.requireNonNull(text, "text"),
                Objects.requireNonNull(query, "query"),
                all,
                Objects.requireNonNull(options, "options"));
    }

    public FullTextReadMetrics readMetrics() {
        return FullTextNative.readMetrics(requireOpen());
    }

    /**
     * Returns the text field used by {@link FullTextIndexWriter#addDocument(long, String)}.
     * The field is read from this index's resolved configuration.
     */
    public String defaultTextField() {
        return FullTextNative.defaultTextField(requireOpen());
    }

    public void prewarm() {
        FullTextNative.prewarm(requireOpen());
    }

    @Override
    public void close() {
        long ptr = nativePtr;
        nativePtr = 0;
        if (ptr != 0) {
            FullTextNative.freeReader(ptr);
        }
    }

    private long requireOpen() {
        if (nativePtr == 0) {
            throw new IllegalStateException("FullTextIndexReader is closed");
        }
        return nativePtr;
    }
}
