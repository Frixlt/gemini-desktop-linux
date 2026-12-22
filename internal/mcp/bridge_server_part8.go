package mcp

import (
	"context"
	"encoding/json"
	"fmt"
	"github.com/sam/gemini-remote-linux/internal/proto"
	"math"
	"strings"
	"time"
)

func formatResetCountdown(d time.Duration) string {
	if d <= 0 {
		return "resets soon"
	}
	totalMins := int64(math.Ceil(d.Minutes()))
	days := totalMins / (60 * 24)
	hours := (totalMins % (60 * 24)) / 60
	mins := totalMins % 60
	switch {
	case days > 0:
		return fmt.Sprintf("in %dd %dh", days, hours)
	case hours > 0:
		return fmt.Sprintf("in %dh %dm", hours, mins)
	default:
		return fmt.Sprintf("in %dm", mins)
	}
}

// SummarizeUsage converts proto.UsageInfo into a summary with used/remaining percentages and time until reset.
func SummarizeUsage(info *proto.UsageInfo, now time.Time) UsageSummary {
	sum := UsageSummary{
		Buckets: []UsageBucketSummary{},
	}
	if info == nil {
		return sum
	}
	sum.NoticeText = info.NoticeText
	sum.SupportURL = info.SupportURL

	for _, b := range info.Buckets {
		ratio := float64(b.UsedRatio)
		if math.IsNaN(ratio) || math.IsInf(ratio, 0) || ratio < 0 {
			ratio = 0
		}
		if ratio > 1 {
			ratio = 1
		}
		usedPct := math.Round(ratio*1000) / 10
		remPct := math.Round((100.0-usedPct)*10) / 10
		if remPct < 0 {
			remPct = 0
		}

		win := "other"
		switch b.BucketType {
		case 1:
			win = "session_5h"
		case 2:
			win = "weekly"
		}

		item := UsageBucketSummary{
			BucketType:       b.BucketType,
			Window:           win,
			Label:            b.Label,
			UsedPercent:      usedPct,
			RemainingPercent: remPct,
			RemainingVal:     b.RemainingVal,
			MaxVal:           b.MaxVal,
			ResetAtUnix:      b.ResetAtUnix,
		}
		if b.ResetAtUnix > 0 {
			rt := time.Unix(b.ResetAtUnix, 0).In(now.Location())
			item.ResetAt = rt.Format("2006-01-02 15:04 MST")
			item.ResetIn = formatResetCountdown(rt.Sub(now))
		}
		sum.Buckets = append(sum.Buckets, item)
	}
	return sum
}

// FormatUsageText formats UsageSummary into a readable text report for terminals and chat.
func FormatUsageText(sum UsageSummary) string {
	if len(sum.Buckets) == 0 {
		return "No quota usage information available."
	}
	var out strings.Builder
	out.WriteString("Gemini Remote/App Quota Usage\n")
	for _, b := range sum.Buckets {
		filled := int(math.Round(b.UsedPercent / 10.0))
		if filled < 0 {
			filled = 0
		}
		if filled > 10 {
			filled = 10
		}
		bar := strings.Repeat("#", filled) + strings.Repeat("-", 10-filled)

		kindTag := b.Label
		switch b.BucketType {
		case 1:
			kindTag = fmt.Sprintf("5-hour session (%s)", b.Label)
		case 2:
			kindTag = fmt.Sprintf("Weekly limit (%s)", b.Label)
		}

		out.WriteString(fmt.Sprintf("  - %s: [%s] Used %.1f%% / Remaining %.1f%%", kindTag, bar, b.UsedPercent, b.RemainingPercent))
		if b.MaxVal > 0 {
			out.WriteString(fmt.Sprintf(" (%d/%d left)", b.RemainingVal, b.MaxVal))
		}
		if b.ResetAt != "" {
			out.WriteString(fmt.Sprintf(" · Resets: %s (%s)", b.ResetAt, b.ResetIn))
		}
		out.WriteByte('\n')
	}
	if strings.TrimSpace(sum.NoticeText) != "" {
		out.WriteString("  Note: " + strings.TrimSpace(sum.NoticeText) + "\n")
	}
	return strings.TrimRight(out.String(), "\n")
}

func (s *BridgeServer) handleUsage(ctx context.Context) bridgeToolCallResult {
	info, err := s.backend.GetUsageInfo(ctx)
	if err != nil {
		return bridgeErrorResult(fmt.Errorf("failed to fetch quota usage: %w", err))
	}
	sum := SummarizeUsage(info, time.Now())
	b, _ := json.MarshalIndent(map[string]any{
		"summary_text": FormatUsageText(sum),
		"usage":        sum,
	}, "", "  ")
	return bridgeTextResult(string(b))
}
