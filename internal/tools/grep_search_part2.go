package tools

import (
	"bufio"
	"bytes"
	"context"
	"errors"
	"io"
	"os"
	"path/filepath"
	"strings"
)

func (e *Executor) grepWithGo(
	parentCtx, searchCtx context.Context,
	searchPath string,
	matcher *grepMatcher,
	limits grepLimits,
) ([]map[string]any, bool, bool, error) {
	var matches []map[string]any
	truncated := false
	timedOut := false
	filesScanned := 0
	var bytesScanned int64

	probeBuf := make([]byte, grepBinaryProbeBytes)
	stopErr := errors.New("grep-stop")

	walkErr := filepath.WalkDir(searchPath, func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		if searchCtx.Err() != nil {
			if parentCtx.Err() != nil {
				return parentCtx.Err()
			}
			truncated = true
			timedOut = true
			return stopErr
		}
		if d.Type()&os.ModeSymlink != 0 {
			return nil
		}
		if d.IsDir() {
			if path != searchPath {
				if _, skip := grepSkipDirs[d.Name()]; skip {
					return filepath.SkipDir
				}
				if isSensitivePath(path, path) {
					return filepath.SkipDir
				}
			}
			return nil
		}
		if isSensitivePath(path, path) {
			return nil
		}
		if _, skipExt := grepSkipExts[strings.ToLower(filepath.Ext(d.Name()))]; skipExt {
			return nil
		}
		if limits.maxFiles > 0 && filesScanned >= limits.maxFiles {
			truncated = true
			return stopErr
		}
		if limits.maxBytes > 0 && bytesScanned >= limits.maxBytes {
			truncated = true
			return stopErr
		}

		info, err := d.Info()
		if err != nil || !info.Mode().IsRegular() || info.Size() == 0 || info.Size() > maxReadFileBytes {
			return nil
		}

		filesScanned++
		hitLimit, hitTimeout, scanErr := scanFileForGrep(
			parentCtx, searchCtx, path, matcher, probeBuf,
			limits, &bytesScanned, &matches,
		)
		if scanErr != nil {
			return scanErr
		}
		if hitTimeout {
			truncated = true
			timedOut = true
			return stopErr
		}
		if hitLimit {
			truncated = true
			return stopErr
		}
		return nil
	})

	if walkErr != nil && !errors.Is(walkErr, stopErr) {
		if parentCtx.Err() != nil {
			return nil, false, false, parentCtx.Err()
		}
		return nil, false, false, walkErr
	}
	return matches, truncated, timedOut, nil
}

type countingReader struct {
	r     io.Reader
	total *int64
}

func (c *countingReader) Read(p []byte) (int, error) {
	n, err := c.r.Read(p)
	*c.total += int64(n)
	return n, err
}

func scanFileForGrep(
	parentCtx, searchCtx context.Context,
	path string,
	matcher *grepMatcher,
	probeBuf []byte,
	limits grepLimits,
	bytesScanned *int64,
	matches *[]map[string]any,
) (hitLimit bool, hitTimeout bool, err error) {
	f, openErr := os.Open(path)
	if openErr != nil {
		return false, false, nil
	}
	defer f.Close()

	// 1) Read only the leading header (up to 8 KB) and immediately skip binary files containing NUL bytes.
	n, probeErr := io.ReadFull(f, probeBuf)
	if probeErr != nil && !errors.Is(probeErr, io.EOF) && !errors.Is(probeErr, io.ErrUnexpectedEOF) {
		return false, false, nil
	}
	*bytesScanned += int64(n)
	if n == 0 || bytes.IndexByte(probeBuf[:n], 0) != -1 {
		return false, false, nil
	}

	var src io.Reader
	if errors.Is(probeErr, io.EOF) || errors.Is(probeErr, io.ErrUnexpectedEOF) {
		src = bytes.NewReader(probeBuf[:n])
	} else {
		rem := int64(maxReadFileBytes) - int64(n)
		if limits.maxBytes > 0 {
			budgetRem := limits.maxBytes - *bytesScanned
			if budgetRem <= 0 {
				return true, false, nil
			}
			if budgetRem < rem {
				rem = budgetRem
			}
		}
		src = io.MultiReader(
			bytes.NewReader(probeBuf[:n]),
			&countingReader{r: io.LimitReader(f, rem), total: bytesScanned},
		)
	}

	reader := bufio.NewReaderSize(src, 32*1024)
	lineNo := 0
	for {
		if lineNo&0x3ff == 0 && searchCtx.Err() != nil {
			if parentCtx.Err() != nil {
				return false, false, parentCtx.Err()
			}
			return true, true, nil
		}

		line, readErr := readLineNoLimit(reader)
		if len(line) > 0 {
			lineNo++
			// If a NUL byte appears mid-file, treat it as binary and stop scanning.
			if bytes.IndexByte(line, 0) != -1 {
				return false, false, nil
			}
			trimmed := bytes.TrimRight(line, "\r\n")
			if matcher.matchLine(trimmed) {
				*matches = append(*matches, map[string]any{
					"path":         path,
					"line_number":  lineNo,
					"line_content": truncateStr(string(trimmed), grepLineTruncateBytes),
				})
				if len(*matches) >= limits.maxMatches {
					return true, false, nil
				}
			}
			if limits.maxBytes > 0 && *bytesScanned >= limits.maxBytes {
				return true, false, nil
			}
		}
		if readErr != nil {
			if errors.Is(readErr, io.EOF) {
				return false, false, nil
			}
			return false, false, nil
		}
	}
}

// readLineNoLimit reads a single line without hitting bufio.Scanner token size limits on long lines.
func readLineNoLimit(r *bufio.Reader) ([]byte, error) {
	line, err := r.ReadSlice('\n')
	if !errors.Is(err, bufio.ErrBufferFull) {
		return line, err
	}
	var full []byte
	full = append(full, line...)
	for errors.Is(err, bufio.ErrBufferFull) {
		line, err = r.ReadSlice('\n')
		full = append(full, line...)
	}
	return full, err
}
