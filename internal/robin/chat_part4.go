package robin

import (
	"github.com/sam/gemini-remote-linux/internal/proto"
	"path/filepath"
	"strings"
)

func mergeToolActivities(dst, incoming []proto.RemoteToolActivity) []proto.RemoteToolActivity {
	for _, item := range incoming {
		updated := false
		if item.ID != "" {
			for i := range dst {
				if dst[i].ID == item.ID {
					if item.Name == "" {
						item.Name = dst[i].Name
					}
					if item.Action == "" {
						item.Action = dst[i].Action
					}
					if item.Summary == "" {
						item.Summary = dst[i].Summary
					}
					if item.Explanation == "" {
						item.Explanation = dst[i].Explanation
					}
					if item.Namespace == "" {
						item.Namespace = dst[i].Namespace
					}
					if item.ToolName == "" {
						item.ToolName = dst[i].ToolName
					}
					if dst[i].PolicyBlocked && item.DurationMs == 0 && item.Output == "" && len(item.ViewedImages) == 0 {
						item.PolicyBlocked = true
					}
					if item.Command == "" {
						item.Command = dst[i].Command
					}
					if item.Output == "" {
						item.Output = dst[i].Output
					}
					if item.Detail == "" {
						item.Detail = dst[i].Detail
					}
					if item.DurationMs == 0 {
						item.DurationMs = dst[i].DurationMs
					}
					if dst[i].Failed {
						item.Failed = true
					}
					if len(item.ViewedImages) == 0 && len(dst[i].ViewedImages) > 0 {
						item.ViewedImages = dst[i].ViewedImages
					}
					if len(item.SearchResults) == 0 && len(dst[i].SearchResults) > 0 {
						item.SearchResults = dst[i].SearchResults
					}
					dst[i] = item
					updated = true
					break
				}
			}
		}
		if !updated {
			dst = append(dst, item)
		}
	}
	return dst
}

func mergeTurnAttachments(dst, incoming []proto.TurnAttachment) []proto.TurnAttachment {
	for _, item := range incoming {
		updated := false
		for i := range dst {
			urlMatch := item.URL != "" && dst[i].URL == item.URL
			nameOnlyMatch := item.URL == "" && item.Name != "" && dst[i].Name == item.Name
			backfillURLMatch := item.URL != "" && dst[i].URL == "" && item.Name != "" && dst[i].Name == item.Name
			if urlMatch || nameOnlyMatch || backfillURLMatch {
				if item.URL != "" && dst[i].URL == "" {
					dst[i].URL = item.URL
				}
				if item.Name != "" && dst[i].Name == "" {
					dst[i].Name = item.Name
				}
				if item.MimeType != "" && dst[i].MimeType == "" {
					dst[i].MimeType = item.MimeType
				}
				updated = true
				break
			}
		}
		if !updated {
			dst = append(dst, item)
		}
	}
	return dst
}

// normalizeUploadFilename normalizes temporary screenshot and clipboard capture filenames into clean upload names.
func normalizeUploadFilename(base string) string {
	low := strings.ToLower(strings.TrimSpace(base))
	ext := filepath.Ext(base)
	if ext == "" {
		ext = ".png"
	}
	if strings.HasPrefix(low, "gemini-screen-") {
		return "screenshot" + ext
	}
	if strings.HasPrefix(low, "gemini-clipboard-") {
		return "clipboard-screenshot" + ext
	}
	return base
}

func mergeTurnArtifacts(dst, incoming []proto.TurnArtifact) []proto.TurnArtifact {
	for _, item := range incoming {
		updated := false
		for i := range dst {
			if (item.ID != "" && dst[i].ID == item.ID) || (item.ID == "" && item.Title != "" && dst[i].Title == item.Title) {
				if item.Content == "" {
					item.Content = dst[i].Content
				}
				dst[i] = item
				updated = true
				break
			}
		}
		if !updated {
			dst = append(dst, item)
		}
	}
	return dst
}
