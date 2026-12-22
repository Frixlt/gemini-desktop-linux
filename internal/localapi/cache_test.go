package localapi

import (
	"context"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	"github.com/sam/gemini-remote-linux/internal/proto"
)

func TestImageCacheLRUAndTTL(t *testing.T) {
	c := newImageCache(20, 2, 50*time.Millisecond)

	c.Put("a", []byte("12345678"), "image/png") // 8B
	c.Put("b", []byte("abcdefgh"), "image/jpeg") // 8B (16B total)

	// Read "a" to promote it to the top of the LRU.
	if got, ct, ok := c.Get("a"); !ok || string(got) != "12345678" || ct != "image/png" {
		t.Fatalf("cache hit failed: ok=%v got=%q ct=%q", ok, got, ct)
	}

	// Adding "c" exceeds maxEntries=2/maxBytes=20, so the oldest entry "b" should be evicted.
	c.Put("c", []byte("ABCDEFGH"), "image/webp")
	if _, _, ok := c.Get("b"); ok {
		t.Fatalf("oldest entry b was not evicted")
	}
	if _, _, ok := c.Get("a"); !ok {
		t.Fatalf("recently accessed entry a should remain cached")
	}

	// Entries larger than maxBytes/2 (10B) must not be cached.
	c.Put("huge", []byte("01234567890"), "image/png")
	if _, _, ok := c.Get("huge"); ok {
		t.Fatalf("entry exceeding single-item size cap was cached")
	}

	// Returns miss after TTL expires.
	time.Sleep(70 * time.Millisecond)
	if _, _, ok := c.Get("a"); ok {
		t.Fatalf("TTL-expired entry still hit")
	}
}

func TestSingleflightGroupDeduplicatesConcurrentCalls(t *testing.T) {
	var sf singleflightGroup[string]
	var calls atomic.Int32

	const workers = 12
	var wg sync.WaitGroup
	results := make([]string, workers)
	for i := 0; i < workers; i++ {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			val, err := sf.Do(context.Background(), "same-key", func(context.Context) (string, error) {
				calls.Add(1)
				time.Sleep(30 * time.Millisecond)
				return "shared-result", nil
			})
			if err != nil {
				t.Errorf("unexpected error: %v", err)
			}
			results[idx] = val
		}(i)
	}
	wg.Wait()

	if got := calls.Load(); got != 1 {
		t.Fatalf("concurrent calls should coalesce to 1 execution: actual=%d", got)
	}
	for i, r := range results {
		if r != "shared-result" {
			t.Fatalf("worker %d result mismatch: %q", i, r)
		}
	}
}

func TestCompactStreamChunkPrefixAndReplace(t *testing.T) {
	var prevText, prevThoughts string

	// 1) First chunk: prefix extension of empty string, so send only Delta and omit Text.
	c1 := compactStreamChunk(proto.ChatStreamChunk{
		Type:     "data",
		Text:     "Hello",
		Thoughts: "Thought 1",
	}, &prevText, &prevThoughts)
	if c1.Text != "" || c1.Delta != "Hello" || c1.Thoughts != "" || c1.ThoughtsDelta != "Thought 1" {
		t.Fatalf("first chunk compaction failed: %+v", c1)
	}

	// 2) Second chunk: pure prefix extension -> send only deltas.
	c2 := compactStreamChunk(proto.ChatStreamChunk{
		Type:     "data",
		Text:     "Hello world",
		Thoughts: "Thought 1 Thought 2",
	}, &prevText, &prevThoughts)
	if c2.Text != "" || c2.Delta != " world" || c2.Thoughts != "" || c2.ThoughtsDelta != " Thought 2" {
		t.Fatalf("prefix-extension chunk compaction failed: %+v", c2)
	}

	// 3) Third chunk: non-prefix replacement -> keep full Text.
	c3 := compactStreamChunk(proto.ChatStreamChunk{
		Type: "data",
		Text: "Completely replaced response",
	}, &prevText, &prevThoughts)
	if c3.Text != "Completely replaced response" || c3.Delta != "" {
		t.Fatalf("non-prefix replacement chunk handling failed: %+v", c3)
	}
}

func TestTTLCacheGenerationPreventsStalePollution(t *testing.T) {
	var tc ttlCache[string]
	started := make(chan struct{})
	releaseOld := make(chan struct{})
	var calls atomic.Int32

	oldResCh := make(chan string, 1)
	go func() {
		v, err := tc.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
			calls.Add(1)
			close(started)
			<-releaseOld
			return "stale-v1", nil
		})
		if err != nil {
			t.Errorf("stale-generation call error: %v", err)
		}
		oldResCh <- v
	}()

	<-started
	tc.Invalidate()

	v2, err := tc.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
		calls.Add(1)
		return "fresh-v2", nil
	})
	if err != nil || v2 != "fresh-v2" {
		t.Fatalf("new-generation result mismatch: val=%q err=%v", v2, err)
	}

	close(releaseOld)
	if gotOld := <-oldResCh; gotOld != "stale-v1" {
		t.Fatalf("stale-generation return value mismatch: %q", gotOld)
	}

	cached, err := tc.GetOrDo(context.Background(), time.Minute, func(ctx context.Context) (string, error) {
		calls.Add(1)
		return "unexpected-v3", nil
	})
	if err != nil || cached != "fresh-v2" {
		t.Fatalf("stale-generation response repopulated cache: got=%q err=%v", cached, err)
	}
	if calls.Load() != 2 {
		t.Fatalf("expected 2 total calls: %d", calls.Load())
	}
}
