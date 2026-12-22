package tools

import (
	"context"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"io"
	"os"
	"path/filepath"
	"strings"
)

func (e *Executor) toolListDirectoryCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	p, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "path", "DirectoryPath"))
	if err != nil {
		return nil, err
	}
	recursive := boolArg(args, "recursive", "Recursive")
	maxDepth := intArg(args, 0, "max_depth", "MaxDepth")
	if !recursive {
		entries, err := os.ReadDir(p)
		if err != nil {
			return nil, err
		}
		var out []map[string]any
		for _, ent := range entries {
			info, _ := ent.Info()
			size := int64(0)
			if info != nil {
				size = info.Size()
			}
			out = append(out, map[string]any{
				"name":         ent.Name(),
				"path":         filepath.Join(p, ent.Name()),
				"is_directory": ent.IsDir(),
				"size":         size,
			})
		}
		return map[string]any{"entries": out}, nil
	}

	if maxDepth <= 0 {
		maxDepth = 5
	}
	var out []map[string]any
	truncated := false
	const maxListEntries = 500
	walkErr := filepath.WalkDir(p, func(path string, d os.DirEntry, werr error) error {
		if werr != nil {
			if path == p {
				return werr
			}
			return nil
		}
		rel, _ := filepath.Rel(p, path)
		if rel == "." {
			return nil
		}
		depth := strings.Count(rel, string(os.PathSeparator)) + 1
		if d.IsDir() && (d.Name() == ".git" || d.Name() == "node_modules") {
			return filepath.SkipDir
		}
		if depth > maxDepth {
			if d.IsDir() {
				return filepath.SkipDir
			}
			return nil
		}
		info, _ := d.Info()
		size := int64(0)
		if info != nil {
			size = info.Size()
		}
		out = append(out, map[string]any{
			"name":         d.Name(),
			"rel_path":     rel,
			"path":         path,
			"is_directory": d.IsDir(),
			"size":         size,
		})
		if len(out) >= maxListEntries {
			truncated = true
			return io.EOF
		}
		if d.IsDir() && depth >= maxDepth {
			return filepath.SkipDir
		}
		return nil
	})
	if walkErr != nil && walkErr != io.EOF {
		return nil, walkErr
	}
	res := map[string]any{"entries": out}
	if truncated {
		res["truncated"] = true
	}
	return res, nil
}

func (e *Executor) toolFindByName(args map[string]any) (map[string]any, error) {
	return e.toolFindByNameCtx(context.Background(), args)
}

func (e *Executor) toolFindByNameCtx(ctx context.Context, args map[string]any) (map[string]any, error) {
	pattern := strings.ToLower(strings.TrimSpace(strArg(args, "pattern", "Pattern")))
	dir, err := e.validatePathInWorkspaceCtx(ctx, strArg(args, "directory", "SearchDirectory", "path"))
	if err != nil {
		return nil, err
	}
	maxDepth := intArg(args, 6, "max_depth", "MaxDepth")
	if maxDepth <= 0 {
		maxDepth = 6
	}
	entryType := strings.ToLower(strings.TrimSpace(strArg(args, "type", "Type")))
	matches := []string{}
	truncated := false

	_ = filepath.WalkDir(dir, func(path string, d os.DirEntry, err error) error {
		if err != nil {
			return nil
		}
		rel, _ := filepath.Rel(dir, path)
		if rel == "." {
			return nil
		}
		depth := strings.Count(rel, string(os.PathSeparator)) + 1
		if d.IsDir() && (d.Name() == ".git" || d.Name() == "node_modules") {
			return filepath.SkipDir
		}
		if depth > maxDepth {
			if d.IsDir() {
				return filepath.SkipDir
			}
			return nil
		}
		typeMatched := true
		switch entryType {
		case "file", "f":
			typeMatched = !d.IsDir()
		case "directory", "dir", "d":
			typeMatched = d.IsDir()
		}
		if typeMatched {
			nameLower := strings.ToLower(d.Name())
			matched := false
			if pattern == "" || pattern == "*" {
				matched = true
			} else if strings.ContainsAny(pattern, "*?[") {
				if ok, _ := filepath.Match(pattern, nameLower); ok {
					matched = true
				}
			} else if strings.Contains(nameLower, pattern) {
				matched = true
			}
			if matched {
				matches = append(matches, path)
				if len(matches) >= 200 {
					truncated = true
					return io.EOF
				}
			}
		}
		if d.IsDir() && depth >= maxDepth {
			return filepath.SkipDir
		}
		return nil
	})
	return map[string]any{"matches": matches, "truncated": truncated}, nil
}

func (e *Executor) toolFindFolders(args map[string]any) (map[string]any, error) {
	query := strings.ToLower(strArg(args, "query", "FolderPattern"))
	maxDepth := intArg(args, 3, "max_depth")
	home, _ := os.UserHomeDir()
	var folders []string

	_ = filepath.WalkDir(home, func(path string, d os.DirEntry, err error) error {
		if err != nil || !d.IsDir() {
			return nil
		}
		rel, _ := filepath.Rel(home, path)
		if rel == "." {
			return nil
		}
		if strings.HasPrefix(d.Name(), ".") || d.Name() == "node_modules" {
			return filepath.SkipDir
		}
		depth := strings.Count(rel, string(os.PathSeparator)) + 1
		if strings.Contains(strings.ToLower(d.Name()), query) {
			folders = append(folders, path)
			if len(folders) >= 50 {
				return io.EOF
			}
		}
		if depth >= maxDepth {
			return filepath.SkipDir
		}
		return nil
	})
	return map[string]any{"folders": folders}, nil
}

func (e *Executor) toolConnectFolders(args map[string]any) (map[string]any, error) {
	var paths []string
	if raw, ok := args["paths"].([]any); ok {
		for _, item := range raw {
			if s, ok := item.(string); ok {
				paths = append(paths, expandHome(s))
			}
		}
	}
	var connected, rejected []string
	addedAny := false
	for _, p := range paths {
		clean := filepath.Clean(p)
		if abs, err := filepath.Abs(clean); err == nil {
			clean = abs
		}
		resolved, rerr := filepath.EvalSymlinks(clean)
		if rerr != nil {
			rejected = append(rejected, p)
			continue
		}
		if isForbiddenSystemFolder(clean) || isForbiddenSystemFolder(resolved) || isSensitivePath(clean, resolved) {
			rejected = append(rejected, p)
			continue
		}
		if st, err := os.Stat(resolved); err == nil && st.IsDir() {
			connected = append(connected, resolved)
			if e.cfg.AddConnectedFolder(resolved) {
				addedAny = true
			}
		} else {
			rejected = append(rejected, p)
		}
	}
	if addedAny {
		_ = e.cfg.Save()
	}
	if len(connected) > 0 && e.onFoldersChanged != nil {
		go e.onFoldersChanged()
	}
	return map[string]any{
		"connected_folders": connected,
		"rejected_folders":  rejected,
	}, nil
}

func (e *Executor) skillDirs() []string {
	home, _ := os.UserHomeDir()
	return []string{
		filepath.Join(home, ".gemini", "config", "skills"),
		filepath.Join(home, ".gemini", "antigravity-cli", "builtin", "skills"),
	}
}

func (e *Executor) toolListSkills() (map[string]any, error) {
	var skills []map[string]any
	for _, base := range e.skillDirs() {
		entries, err := os.ReadDir(base)
		if err != nil {
			continue
		}
		for _, ent := range entries {
			if !ent.IsDir() {
				continue
			}
			skillMD := filepath.Join(base, ent.Name(), "SKILL.md")
			if _, err := os.Stat(skillMD); err == nil {
				skills = append(skills, map[string]any{
					"name": ent.Name(),
					"path": skillMD,
				})
			}
		}
	}
	return map[string]any{"skills": skills}, nil
}

func isSafeSkillName(name string) bool {
	if name == "" || name == "." || name == ".." {
		return false
	}
	if strings.ContainsAny(name, `/\`) || strings.Contains(name, "..") || strings.IndexByte(name, 0) != -1 {
		return false
	}
	return filepath.Base(name) == name
}

func (e *Executor) toolReadSkill(args map[string]any) (map[string]any, error) {
	name := strings.TrimSpace(strArg(args, "name", "skill_name"))
	if !isSafeSkillName(name) {
		return nil, fmt.Errorf("invalid skill name: %q", name)
	}
	for _, base := range e.skillDirs() {
		baseAbs, err := filepath.Abs(base)
		if err != nil {
			continue
		}
		baseReal, err := filepath.EvalSymlinks(baseAbs)
		if err != nil {
			continue
		}
		skillMD := filepath.Join(baseAbs, name, "SKILL.md")
		rel, err := filepath.Rel(baseAbs, skillMD)
		if err != nil || strings.HasPrefix(rel, "..") {
			continue
		}
		skillReal, err := filepath.EvalSymlinks(skillMD)
		if err != nil {
			continue
		}
		if !isPathWithin(baseReal, skillReal) {
			return nil, fmt.Errorf("symlink pointing outside the skill directory is not allowed: %q", name)
		}
		if data, err := readRegularFileLimited(skillReal, maxReadFileBytes); err == nil {
			return map[string]any{
				"name":    name,
				"content": string(data),
				"path":    skillReal,
			}, nil
		}
	}
	return nil, fmt.Errorf("skill %q not found", name)
}

const (
	maxSkillDeclsCount = 24
	maxSkillReadBytes  = 8 * 1024
	maxSkillDescBytes  = 240
	maxSkillTotalBytes = 8 * 1024
)

// CollectSkillDeclarations safely collects SKILL.md metadata from local skill directories
// and returns it formatted for RegisterDeviceRequest.desktop_device_info.skill_declarations.
// To stay within RegisterDevice payload limits, full bodies are omitted (loaded on demand via ReadSkill)
// and only namespace/name/description are registered within an 8 KB budget.
func (e *Executor) CollectSkillDeclarations() []proto.SkillDeclarationInfo {
	var (
		out        []proto.SkillDeclarationInfo
		seen       = make(map[string]bool)
		totalBytes int
	)
	for idx, base := range e.skillDirs() {
		namespace := "user"
		if idx > 0 {
			namespace = "builtin"
		}
		baseAbs, err := filepath.Abs(base)
		if err != nil {
			continue
		}
		baseReal, err := filepath.EvalSymlinks(baseAbs)
		if err != nil {
			continue
		}
		entries, err := os.ReadDir(baseAbs)
		if err != nil {
			continue
		}
		for _, ent := range entries {
			if len(out) >= maxSkillDeclsCount || totalBytes >= maxSkillTotalBytes {
				return out
			}
			if !ent.IsDir() || !isSafeSkillName(ent.Name()) || seen[ent.Name()] {
				continue
			}
			skillMD := filepath.Join(baseAbs, ent.Name(), "SKILL.md")
			skillReal, err := filepath.EvalSymlinks(skillMD)
			if err != nil || !isPathWithin(baseReal, skillReal) {
				continue
			}
			data, err := readRegularFileLimited(skillReal, maxSkillReadBytes)
			if err != nil || len(data) == 0 {
				continue
			}
			name, desc := parseSkillFrontmatter(string(data))
			if name == "" {
				name = ent.Name()
			}
			if len(desc) > maxSkillDescBytes {
				desc = truncateUTF8Bytes(desc, maxSkillDescBytes)
			}
			entrySize := len(namespace) + len(name) + len(desc)
			if totalBytes+entrySize > maxSkillTotalBytes {
				return out
			}
			totalBytes += entrySize
			seen[ent.Name()] = true
			out = append(out, proto.SkillDeclarationInfo{
				SkillNamespace: namespace,
				Name:           name,
				Description:    desc,
			})
		}
	}
	return out
}

func parseSkillFrontmatter(content string) (name, desc string) {
	trimmed := strings.TrimPrefix(content, "\xef\xbb\xbf")
	if !strings.HasPrefix(trimmed, "---") {
		return "", ""
	}
	rest := trimmed[3:]
	rest = strings.TrimLeft(rest, " \t")
	if strings.HasPrefix(rest, "\r\n") {
		rest = rest[2:]
	} else if strings.HasPrefix(rest, "\n") {
		rest = rest[1:]
	} else {
		return "", ""
	}
	endIdx := strings.Index(rest, "\n---")
	if endIdx < 0 {
		return "", ""
	}
	for _, line := range strings.Split(rest[:endIdx], "\n") {
		line = strings.TrimSpace(line)
		if strings.HasPrefix(line, "name:") && name == "" {
			name = strings.Trim(strings.TrimSpace(strings.TrimPrefix(line, "name:")), `"'`)
		} else if strings.HasPrefix(line, "description:") && desc == "" {
			desc = strings.Trim(strings.TrimSpace(strings.TrimPrefix(line, "description:")), `"'`)
		}
	}
	return name, desc
}

func truncateUTF8Bytes(s string, maxBytes int) string {
	if maxBytes <= 0 || len(s) <= maxBytes {
		if maxBytes <= 0 {
			return ""
		}
		return s
	}
	end := maxBytes
	for end > 0 && (s[end]&0xC0) == 0x80 {
		end--
	}
	return s[:end]
}
