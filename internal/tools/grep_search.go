package tools

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os/exec"
	"regexp"
	"strings"
	"syscall"
	"time"
)

const (
	grepMaxMatches        = 100
	grepSearchTimeout     = 20 * time.Second
	grepBinaryProbeBytes  = 8 * 1024
	grepMaxFilesScanned   = 20000
	grepMaxBytesScanned   = 256 * 1024 * 1024 // 256MB
	grepLineTruncateBytes = 300
)

var grepSkipDirs = map[string]struct{}{
	".git":          {},
	"node_modules":  {},
	"target":        {},
	"build":         {},
	"dist":          {},
	".gradle":       {},
	".venv":         {},
	"venv":          {},
	"__pycache__":   {},
	".next":         {},
	".nuxt":         {},
	".cache":        {},
	"vendor":        {},
	".idea":         {},
	".tox":          {},
	".mypy_cache":   {},
	".pytest_cache": {},
	"coverage":      {},
	".turbo":        {},
	".svelte-kit":   {},
}

var grepSkipExts = map[string]struct{}{
	".png": {}, ".jpg": {}, ".jpeg": {}, ".gif": {}, ".webp": {}, ".ico": {}, ".bmp": {},
	".pdf": {}, ".zip": {}, ".tar": {}, ".gz": {}, ".bz2": {}, ".xz": {}, ".zst": {}, ".7z": {}, ".rar": {},
	".jar": {}, ".war": {}, ".ear": {}, ".class": {},
	".o": {}, ".a": {}, ".so": {}, ".dylib": {}, ".dll": {}, ".exe": {}, ".rlib": {}, ".rmeta": {}, ".wasm": {},
	".pyc": {}, ".pyo": {},
	".mp3": {}, ".mp4": {}, ".mov": {}, ".avi": {}, ".mkv": {}, ".wav": {}, ".flac": {},
	".woff": {}, ".woff2": {}, ".ttf": {}, ".otf": {}, ".eot": {},
	".db": {}, ".sqlite": {}, ".sqlite3": {},
	".bin": {}, ".dat": {}, ".pack": {}, ".idx": {}, ".bundle": {},
}

type grepMatcher struct {
	useRegex        bool
	caseInsensitive bool
	queryBytes      []byte
	lowerASCII      []byte // fast path for literal + case-insensitive + ASCII-only queries
	prefixBytes     []byte // literal prefix pre-filtering for regular expressions
	prefixComplete  bool
	re              *regexp.Regexp
}

func newGrepMatcher(query string, isRegex, caseInsensitive bool) *grepMatcher {
	m := &grepMatcher{
		useRegex:        isRegex,
		caseInsensitive: caseInsensitive,
	}
	flags := ""
	if caseInsensitive {
		flags = "(?i)"
	}

	if isRegex {
		re, err := regexp.Compile(flags + query)
		if err == nil {
			m.re = re
			if !caseInsensitive {
				if prefix, complete := re.LiteralPrefix(); prefix != "" {
					m.prefixBytes = []byte(prefix)
					m.prefixComplete = complete
				}
			}
			return m
		}
		// Fall back to literal search while preserving case_insensitive for invalid regular expressions.
		m.useRegex = false
	}

	m.queryBytes = []byte(query)
	if caseInsensitive {
		if isASCIIString(query) {
			m.lowerASCII = []byte(strings.ToLower(query))
		} else {
			m.re = regexp.MustCompile("(?i)" + regexp.QuoteMeta(query))
		}
	}
	return m
}

func (m *grepMatcher) matchLine(line []byte) bool {
	if m.useRegex {
		if len(m.prefixBytes) > 0 {
			if !bytes.Contains(line, m.prefixBytes) {
				return false
			}
			if m.prefixComplete {
				return true
			}
		}
		return m.re.Match(line)
	}
	if !m.caseInsensitive {
		return bytes.Contains(line, m.queryBytes)
	}
	if len(m.lowerASCII) > 0 {
		return containsFoldASCII(line, m.lowerASCII)
	}
	return m.re.Match(line)
}

func isASCIIString(s string) bool {
	for i := 0; i < len(s); i++ {
		if s[i] >= 0x80 {
			return false
		}
	}
	return true
}

// containsFoldASCII reports whether haystack contains needle using ASCII case-insensitive matching without allocations.
func containsFoldASCII(haystack, lowerNeedle []byte) bool {
	nLen := len(lowerNeedle)
	if nLen == 0 {
		return true
	}
	if len(haystack) < nLen {
		return false
	}
	first := lowerNeedle[0]
	limit := len(haystack) - nLen
	for i := 0; i <= limit; i++ {
		c := haystack[i]
		if c >= 'A' && c <= 'Z' {
			c += 'a' - 'A'
		}
		if c != first {
			continue
		}
		matched := true
		for j := 1; j < nLen; j++ {
			hc := haystack[i+j]
			if hc >= 'A' && hc <= 'Z' {
				hc += 'a' - 'A'
			}
			if hc != lowerNeedle[j] {
				matched = false
				break
			}
		}
		if matched {
			return true
		}
	}
	return false
}

type grepLimits struct {
	maxMatches int
	maxFiles   int
	maxBytes   int64
	timeout    time.Duration
	disableRG  bool
}

func defaultGrepLimits() grepLimits {
	return grepLimits{
		maxMatches: grepMaxMatches,
		maxFiles:   grepMaxFilesScanned,
		maxBytes:   grepMaxBytesScanned,
		timeout:    grepSearchTimeout,
	}
}

func (e *Executor) toolGrepSearch(ctx context.Context, args map[string]any) (map[string]any, error) {
	return e.toolGrepSearchWithLimits(ctx, args, defaultGrepLimits())
}

func (e *Executor) toolGrepSearchWithLimits(ctx context.Context, args map[string]any, limits grepLimits) (map[string]any, error) {
	if ctx == nil {
		ctx = context.Background()
	}
	query := strArg(args, "query", "Query")
	if query == "" {
		return nil, fmt.Errorf("query is empty")
	}
	searchPath, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "SearchPath"))
	if err != nil {
		return nil, err
	}
	isRegex := boolArg(args, "is_regex", "IsRegex")
	caseInsensitive := boolArg(args, "case_insensitive", "CaseInsensitive")

	matcher := newGrepMatcher(query, isRegex, caseInsensitive)

	searchCtx := ctx
	var cancel context.CancelFunc
	if limits.timeout > 0 {
		searchCtx, cancel = context.WithTimeout(ctx, limits.timeout)
		defer cancel()
	}

	if !limits.disableRG {
		if rgPath, lookErr := exec.LookPath("rg"); lookErr == nil {
			matches, truncated, timedOut, rgErr := e.grepWithRG(ctx, searchCtx, rgPath, searchPath, query, matcher.useRegex, caseInsensitive, limits.maxMatches)
			if rgErr == nil {
				return buildGrepResult(matches, truncated, timedOut), nil
			}
			// If the parent context is already canceled, exit immediately without falling back.
			if ctx.Err() != nil {
				return nil, ctx.Err()
			}
		}
	}

	matches, truncated, timedOut, goErr := e.grepWithGo(ctx, searchCtx, searchPath, matcher, limits)
	if goErr != nil {
		return nil, goErr
	}
	return buildGrepResult(matches, truncated, timedOut), nil
}

func buildGrepResult(matches []map[string]any, truncated, timedOut bool) map[string]any {
	res := map[string]any{
		"matches":   matches,
		"truncated": truncated,
	}
	if timedOut {
		res["timed_out"] = true
	}
	return res
}

type rgJSONEvent struct {
	Type string `json:"type"`
	Data struct {
		Path struct {
			Text string `json:"text"`
		} `json:"path"`
		Lines struct {
			Text string `json:"text"`
		} `json:"lines"`
		LineNumber int `json:"line_number"`
	} `json:"data"`
}

func (e *Executor) grepWithRG(
	parentCtx, searchCtx context.Context,
	rgPath, searchPath, query string,
	useRegex, caseInsensitive bool,
	maxMatches int,
) ([]map[string]any, bool, bool, error) {
	rgCtx, rgCancel := context.WithCancel(searchCtx)
	defer rgCancel()

	rgArgs := []string{
		"--json",
		"--no-follow",
		"--hidden",
		fmt.Sprintf("--max-filesize=%d", maxReadFileBytes),
	}
	for dir := range grepSkipDirs {
		rgArgs = append(rgArgs, "--glob=!"+dir+"/")
	}
	// Exclude sensitive paths upfront even when the entire home directory is connected.
	rgArgs = append(rgArgs, "--glob=!.ssh/", "--glob=!.gnupg/", "--glob=!.aws/")

	if caseInsensitive {
		rgArgs = append(rgArgs, "-i")
	} else {
		rgArgs = append(rgArgs, "-s")
	}
	if !useRegex {
		rgArgs = append(rgArgs, "-F")
	}
	rgArgs = append(rgArgs, "-e", query, "--", searchPath)

	cmd := exec.CommandContext(rgCtx, rgPath, rgArgs...)
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}

	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return nil, false, false, err
	}
	if err := cmd.Start(); err != nil {
		return nil, false, false, err
	}

	var matches []map[string]any
	truncated := false
	reader := bufio.NewReaderSize(stdout, 64*1024)
	matchMarker := []byte(`"type":"match"`)

	for {
		line, readErr := readLineNoLimit(reader)
		if len(line) > 0 && bytes.Contains(line, matchMarker) {
			var ev rgJSONEvent
			if json.Unmarshal(line, &ev) == nil && ev.Type == "match" && ev.Data.Path.Text != "" {
				p := ev.Data.Path.Text
				if !isSensitivePath(p, p) {
					text := strings.TrimRight(ev.Data.Lines.Text, "\r\n")
					matches = append(matches, map[string]any{
						"path":         p,
						"line_number":  ev.Data.LineNumber,
						"line_content": truncateStr(text, grepLineTruncateBytes),
					})
					if len(matches) >= maxMatches {
						truncated = true
						rgCancel()
						killProcessGroup(cmd)
						break
					}
				}
			}
		}
		if readErr != nil {
			if errors.Is(readErr, io.EOF) {
				break
			}
			break
		}
	}

	if searchCtx.Err() != nil {
		killProcessGroup(cmd)
	}
	waitErr := cmd.Wait()

	if truncated {
		return matches, true, false, nil
	}
	if parentCtx.Err() != nil {
		return nil, false, false, parentCtx.Err()
	}
	if errors.Is(searchCtx.Err(), context.DeadlineExceeded) {
		return matches, true, true, nil
	}
	if waitErr != nil {
		var exitErr *exec.ExitError
		// rg exit code 1 means "no matches" (normal).
		if errors.As(waitErr, &exitErr) && exitErr.ExitCode() == 1 {
			return matches, false, false, nil
		}
		return nil, false, false, waitErr
	}
	return matches, false, false, nil
}
