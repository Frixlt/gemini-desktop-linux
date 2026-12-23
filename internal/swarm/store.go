package swarm

import (
	"bufio"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"syscall"
	"time"
)

const (
	// MaxParallelPerProfile is the hard cap of simultaneous active agents per Google account profile
	// (including the primary/coordinator session when running on the same profile).
	MaxParallelPerProfile = 15

	DefaultMaxMessages      = 0 // 0 = unlimited
	DefaultMaxWakesPerAgent = 8
	DefaultReadLimit        = 0 // 0 = unlimited
	MaxReadLimit            = 0 // 0 = unlimited
	staleWorkingTTL         = 30 * time.Minute
)

var (
	ErrCapacityReached = errors.New("swarm profile capacity reached")
	ErrSwarmStopped    = errors.New("swarm is stopped")
	ErrMessageLimit    = errors.New("swarm message limit reached")
	ErrWakeLimit       = errors.New("agent wake limit reached")

	mentionRe    = regexp.MustCompile(`(^|[\s(\[{])@([a-zA-Z0-9][a-zA-Z0-9_-]{0,63})`)
	safeIDRe     = regexp.MustCompile(`[^a-zA-Z0-9._-]+`)
	screenshotRe = regexp.MustCompile(`(?i)^\s*screenshot:\s*([^|]+?)(?:\s*\|\s*(.*))?$`)
)

// ScreenshotRef represents a timeline screenshot flagged in a board post.
type ScreenshotRef struct {
	Path    string `json:"path"`
	Caption string `json:"caption,omitempty"`
	Seq     int64  `json:"seq"`
	Author  string `json:"author"`
}

// BoardMessage is a single append-only post on a swarm board.
type BoardMessage struct {
	Seq         int64           `json:"seq"`
	Timestamp   int64           `json:"timestamp"`
	Author      string          `json:"author"`
	Profile     string          `json:"profile,omitempty"`
	Channel     string          `json:"channel"`
	Text        string          `json:"text"`
	Mentions    []string        `json:"mentions,omitempty"`
	Screenshots []ScreenshotRef `json:"screenshots,omitempty"`
}

// Member tracks a live or retired participant in a swarm.
type Member struct {
	Name           string   `json:"name"`
	Role           string   `json:"role,omitempty"`
	Profile        string   `json:"profile"`
	JobID          string   `json:"job_id,omitempty"`
	ConversationID string   `json:"conversation_id,omitempty"`
	Channels       []string `json:"channels,omitempty"`
	State          string   `json:"state"` // working | waiting | stopped | done | failed
	ParkedOn       string   `json:"parked_on,omitempty"` // mentions | anything
	ParkedSinceSeq int64    `json:"parked_since_seq,omitempty"`
	LastReadSeq    int64    `json:"last_read_seq,omitempty"`
	LastPostSeq    int64    `json:"last_post_seq,omitempty"`
	LastPostAt     int64    `json:"last_post_at,omitempty"`
	WakeCount      int      `json:"wake_count,omitempty"`
	UpdatedAt      int64    `json:"updated_at"`
}

// PlanGoal summarizes the overall objective for the Swarm UI Overview.
type PlanGoal struct {
	Title string `json:"title"`
	Line  string `json:"line,omitempty"`
}

// PlanThread groups related tasks/agents by outcome.
type PlanThread struct {
	ID    string   `json:"id"`
	Title string   `json:"title"`
	Goal  string   `json:"goal,omitempty"`
	Now   string   `json:"now,omitempty"`
	State string   `json:"state,omitempty"` // blocked | active | queued | done
	Tasks []string `json:"tasks,omitempty"`
}

// Plan holds coordinator metadata and guardrails for a swarm.
type Plan struct {
	Goal             PlanGoal          `json:"goal"`
	Tasks            map[string]string `json:"tasks,omitempty"`
	Threads          []PlanThread      `json:"threads,omitempty"`
	Stopped          bool              `json:"stopped,omitempty"`
	StopReason       string            `json:"stop_reason,omitempty"`
	MaxMessages      int               `json:"max_messages,omitempty"`
	MaxWakesPerAgent int               `json:"max_wakes_per_agent,omitempty"`
	UpdatedAt        int64             `json:"updated_at"`
}

// ProfileSlotInfo summarizes active vs max parallel slots on a single account profile.
type ProfileSlotInfo struct {
	Profile string `json:"profile"`
	Active  int    `json:"active"`
	Limit   int    `json:"limit"`
	Online  bool   `json:"online"`
}

// Snapshot is the full state returned to the Swarm UI panel and MCP callers.
type Snapshot struct {
	SwarmID       string                     `json:"swarm_id"`
	Plan          Plan                       `json:"plan"`
	HeadSeq       int64                      `json:"head_seq"`
	Members       []Member                   `json:"members"`
	Messages      []BoardMessage             `json:"messages"`
	Screenshots   []ScreenshotRef            `json:"screenshots,omitempty"`
	Channels      []string                   `json:"channels"`
	ProfileSlots  map[string]ProfileSlotInfo `json:"profile_slots,omitempty"`
	TotalActive   int                        `json:"total_active"`
	TotalCapacity int                        `json:"total_capacity"`
}

// Summary is a compact list entry for GET /v1/swarms and swarm_list.
type Summary struct {
	SwarmID       string `json:"swarm_id"`
	GoalTitle     string `json:"goal_title,omitempty"`
	GoalLine      string `json:"goal_line,omitempty"`
	HeadSeq       int64  `json:"head_seq"`
	ActiveMembers int    `json:"active_members"`
	TotalMembers  int    `json:"total_members"`
	Stopped       bool   `json:"stopped"`
	UpdatedAt     int64  `json:"updated_at"`
}

type rosterFile struct {
	Members map[string]Member `json:"members"`
}

// Store persists cross-process, cross-profile swarm state under a shared runtime directory.
type Store struct {
	rootDir string
}

// DefaultRootDir returns the shared per-user runtime directory for all profiles.
func DefaultRootDir() string {
	if runtimeDir := strings.TrimSpace(os.Getenv("XDG_RUNTIME_DIR")); runtimeDir != "" {
		if st, err := os.Stat(runtimeDir); err == nil && st.IsDir() {
			return filepath.Join(runtimeDir, "gemini-remote", "swarms")
		}
	}
	return filepath.Join(os.TempDir(), fmt.Sprintf("gemini-remote-swarms-%d", os.Getuid()))
}

// NewStore opens or creates a Store at rootDir (or DefaultRootDir when empty).
func NewStore(rootDir string) *Store {
	if strings.TrimSpace(rootDir) == "" {
		rootDir = DefaultRootDir()
	}
	return &Store{rootDir: rootDir}
}

// RootDir returns the store's filesystem root.
func (s *Store) RootDir() string {
	return s.rootDir
}

// SanitizeID normalizes swarm, channel, or agent identifiers.
func SanitizeID(raw string) string {
	trimmed := strings.TrimSpace(raw)
	trimmed = strings.TrimPrefix(trimmed, "#")
	trimmed = strings.TrimPrefix(trimmed, "@")
	cleaned := safeIDRe.ReplaceAllString(trimmed, "-")
	cleaned = strings.Trim(cleaned, "-.")
	if len(cleaned) > 64 {
		cleaned = cleaned[:64]
	}
	return cleaned
}

func normalizeChannel(raw string) string {
	ch := strings.ToLower(SanitizeID(raw))
	if ch == "" {
		return "main"
	}
	return ch
}

// NormalizeProfileName maps empty, "default", and "1" to the canonical "default" profile name.
func NormalizeProfileName(raw string) string {
	p := strings.TrimSpace(raw)
	if p == "" || strings.EqualFold(p, "default") || p == "1" {
		return "default"
	}
	return p
}

// ParseProfileList splits a comma-separated profile specification (e.g. "1,3,4") into unique canonical names.
func ParseProfileList(raw string) []string {
	var out []string
	seen := map[string]struct{}{}
	for _, part := range strings.Split(raw, ",") {
		part = strings.TrimSpace(part)
		if part == "" || strings.EqualFold(part, "auto") {
			continue
		}
		norm := NormalizeProfileName(part)
		if _, ok := seen[norm]; ok {
			continue
		}
		seen[norm] = struct{}{}
		out = append(out, norm)
	}
	return out
}

func normalizeProfileName(raw string) string {
	return NormalizeProfileName(raw)
}

// ParseMentions extracts unique lowercased @mentions from post text.
func ParseMentions(text string) []string {
	matches := mentionRe.FindAllStringSubmatch(text, -1)
	if len(matches) == 0 {
		return nil
	}
	seen := make(map[string]struct{}, len(matches))
	out := make([]string, 0, len(matches))
	for _, m := range matches {
		if len(m) < 3 {
			continue
		}
		name := strings.ToLower(strings.TrimSpace(m[2]))
		if name == "" {
			continue
		}
		if _, ok := seen[name]; ok {
			continue
		}
		seen[name] = struct{}{}
		out = append(out, name)
	}
	return out
}

// ParseScreenshots extracts "Screenshot: <path> | <caption>" lines from post text.
func ParseScreenshots(text string, seq int64, author string) []ScreenshotRef {
	var out []ScreenshotRef
	for _, line := range strings.Split(text, "\n") {
		m := screenshotRe.FindStringSubmatch(line)
		if len(m) < 2 {
			continue
		}
		p := strings.TrimSpace(m[1])
		if p == "" {
			continue
		}
		caption := ""
		if len(m) >= 3 {
			caption = strings.TrimSpace(m[2])
		}
		out = append(out, ScreenshotRef{
			Path:    p,
			Caption: caption,
			Seq:     seq,
			Author:  author,
		})
	}
	return out
}

func (s *Store) swarmDir(swarmID string) (string, error) {
	id := SanitizeID(swarmID)
	if id == "" {
		return "", fmt.Errorf("invalid swarm_id")
	}
	dir := filepath.Join(s.rootDir, id)
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return "", err
	}
	return dir, nil
}

func (s *Store) withSwarmLock(swarmID string, fn func(dir string) error) error {
	dir, err := s.swarmDir(swarmID)
	if err != nil {
		return err
	}
	lockPath := filepath.Join(dir, ".lock")
	lf, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR, 0o600)
	if err != nil {
		return err
	}
	defer lf.Close()
	if err := syscall.Flock(int(lf.Fd()), syscall.LOCK_EX); err != nil {
		return err
	}
	defer func() { _ = syscall.Flock(int(lf.Fd()), syscall.LOCK_UN) }()
	return fn(dir)
}

func writeJSONAtomic(path string, v any) error {
	data, err := json.MarshalIndent(v, "", "  ")
	if err != nil {
		return err
	}
	tmp := fmt.Sprintf("%s.tmp.%d", path, time.Now().UnixNano())
	if err := os.WriteFile(tmp, data, 0o600); err != nil {
		return err
	}
	return os.Rename(tmp, path)
}

func readPlanUnlocked(dir string) Plan {
	var p Plan
	raw, err := os.ReadFile(filepath.Join(dir, "plan.json"))
	if err == nil {
		_ = json.Unmarshal(raw, &p)
	}
	if p.MaxMessages <= 0 {
		p.MaxMessages = DefaultMaxMessages
	}
	if p.MaxWakesPerAgent <= 0 {
		p.MaxWakesPerAgent = DefaultMaxWakesPerAgent
	}
	return p
}

func readRosterUnlocked(dir string) rosterFile {
	rf := rosterFile{Members: make(map[string]Member)}
	raw, err := os.ReadFile(filepath.Join(dir, "roster.json"))
	if err == nil {
		_ = json.Unmarshal(raw, &rf)
		if rf.Members == nil {
			rf.Members = make(map[string]Member)
		}
	}
	return rf
}

func readBoardUnlocked(dir string) ([]BoardMessage, error) {
	f, err := os.Open(filepath.Join(dir, "board.jsonl"))
	if err != nil {
		if os.IsNotExist(err) {
			return nil, nil
		}
		return nil, err
	}
	defer f.Close()

	var msgs []BoardMessage
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 0, 64*1024), 2*1024*1024)
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		var m BoardMessage
		if err := json.Unmarshal([]byte(line), &m); err == nil && m.Seq > 0 {
			msgs = append(msgs, m)
		}
	}
	return msgs, sc.Err()
}

// UpsertMember registers or updates a member in the swarm roster.
func (s *Store) UpsertMember(swarmID string, m Member) error {
	name := strings.ToLower(SanitizeID(m.Name))
	if name == "" {
		return fmt.Errorf("agent_name is required")
	}
	m.Name = name
	m.Profile = normalizeProfileName(m.Profile)
	if m.State == "" {
		m.State = "working"
	}
	if len(m.Channels) == 0 {
		m.Channels = []string{"main"}
	} else {
		norm := make([]string, 0, len(m.Channels)+1)
		hasMain := false
		seen := make(map[string]struct{}, len(m.Channels))
		for _, ch := range m.Channels {
			c := normalizeChannel(ch)
			if c == "main" {
				hasMain = true
			}
			if _, ok := seen[c]; !ok {
				seen[c] = struct{}{}
				norm = append(norm, c)
			}
		}
		if !hasMain {
			norm = append([]string{"main"}, norm...)
		}
		m.Channels = norm
	}

	return s.withSwarmLock(swarmID, func(dir string) error {
		rf := readRosterUnlocked(dir)
		if prev, ok := rf.Members[name]; ok {
			if m.Role == "" {
				m.Role = prev.Role
			}
			if m.JobID == "" {
				m.JobID = prev.JobID
			}
			if m.ConversationID == "" {
				m.ConversationID = prev.ConversationID
			}
			if m.LastReadSeq == 0 {
				m.LastReadSeq = prev.LastReadSeq
			}
			if m.LastPostSeq == 0 {
				m.LastPostSeq = prev.LastPostSeq
			}
			if m.LastPostAt == 0 {
				m.LastPostAt = prev.LastPostAt
			}
			if m.WakeCount == 0 {
				m.WakeCount = prev.WakeCount
			}
		}
		m.UpdatedAt = time.Now().Unix()
		rf.Members[name] = m
		return writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
	})
}

// UpdateMemberState updates only state (and optional job/conversation IDs) of an existing member.
func (s *Store) UpdateMemberState(swarmID, agentName, state, convID string) error {
	name := strings.ToLower(SanitizeID(agentName))
	if name == "" {
		return nil
	}
	return s.withSwarmLock(swarmID, func(dir string) error {
		rf := readRosterUnlocked(dir)
		m, ok := rf.Members[name]
		if !ok {
			return nil
		}
		if state != "" {
			m.State = state
		}
		if convID != "" {
			m.ConversationID = convID
		}
		if state != "waiting" {
			m.ParkedOn = ""
			m.ParkedSinceSeq = 0
		}
		m.UpdatedAt = time.Now().Unix()
		rf.Members[name] = m
		return writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
	})
}

// Post appends a message to board.jsonl and returns the created message and parsed @mentions.
func (s *Store) Post(swarmID, author, profile, channel, text string) (*BoardMessage, []string, error) {
	author = strings.ToLower(SanitizeID(author))
	if author == "" {
		author = "coordinator"
	}
	text = strings.TrimSpace(text)
	if text == "" {
		return nil, nil, fmt.Errorf("post text is required")
	}
	ch := normalizeChannel(channel)
	prof := normalizeProfileName(profile)

	var created *BoardMessage
	var mentions []string
	err := s.withSwarmLock(swarmID, func(dir string) error {
		plan := readPlanUnlocked(dir)
		if plan.Stopped {
			return ErrSwarmStopped
		}
		msgs, err := readBoardUnlocked(dir)
		if err != nil {
			return err
		}
		// Board message count is unlimited (no hard message cap).
		nextSeq := int64(1)
		if len(msgs) > 0 {
			nextSeq = msgs[len(msgs)-1].Seq + 1
		}
		mentions = ParseMentions(text)
		shots := ParseScreenshots(text, nextSeq, author)
		now := time.Now().Unix()
		msg := BoardMessage{
			Seq:         nextSeq,
			Timestamp:   now,
			Author:      author,
			Profile:     prof,
			Channel:     ch,
			Text:        text,
			Mentions:    mentions,
			Screenshots: shots,
		}
		line, err := json.Marshal(msg)
		if err != nil {
			return err
		}
		f, err := os.OpenFile(filepath.Join(dir, "board.jsonl"), os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
		if err != nil {
			return err
		}
		_, werr := f.Write(append(line, '\n'))
		cerr := f.Close()
		if werr != nil {
			return werr
		}
		if cerr != nil {
			return cerr
		}

		rf := readRosterUnlocked(dir)
		m, ok := rf.Members[author]
		if !ok {
			m = Member{
				Name:     author,
				Profile:  prof,
				Channels: []string{"main"},
				State:    "working",
			}
		}
		m.LastPostSeq = nextSeq
		m.LastPostAt = now
		if m.LastReadSeq < nextSeq {
			m.LastReadSeq = nextSeq
		}
		m.UpdatedAt = now
		rf.Members[author] = m
		if err := writeJSONAtomic(filepath.Join(dir, "roster.json"), rf); err != nil {
			return err
		}
		created = &msg
		return nil
	})
	return created, mentions, err
}

func memberHasChannel(m Member, ch string) bool {
	if ch == "main" {
		return true
	}
	for _, c := range m.Channels {
		if c == ch || c == "*" {
			return true
		}
	}
	return false
}

// Read fetches messages with seq > since, filtered by channel (or the reader's subscribed channels).
func (s *Store) Read(swarmID, readerAgent string, since int64, channel string, limit int) ([]BoardMessage, int64, error) {
	if limit <= 0 {
		limit = 0 // unlimited
	}
	reader := strings.ToLower(SanitizeID(readerAgent))
	filterCh := ""
	if strings.TrimSpace(channel) != "" && strings.TrimSpace(channel) != "*" {
		filterCh = normalizeChannel(channel)
	}

	var out []BoardMessage
	var headSeq int64
	err := s.withSwarmLock(swarmID, func(dir string) error {
		msgs, err := readBoardUnlocked(dir)
		if err != nil {
			return err
		}
		if len(msgs) > 0 {
			headSeq = msgs[len(msgs)-1].Seq
		}
		rf := readRosterUnlocked(dir)
		var readerMember *Member
		if reader != "" {
			if m, ok := rf.Members[reader]; ok {
				cp := m
				readerMember = &cp
			}
		}

		var maxSeen int64
		for _, m := range msgs {
			if m.Seq <= since {
				continue
			}
			if filterCh != "" && m.Channel != filterCh {
				continue
			}
			if filterCh == "" && readerMember != nil && !memberHasChannel(*readerMember, m.Channel) {
				// Still deliver direct @mentions even from another channel.
				mentioned := false
				for _, mn := range m.Mentions {
					if mn == reader || mn == "all" {
						mentioned = true
						break
					}
				}
				if !mentioned {
					continue
				}
			}
			out = append(out, m)
			maxSeen = m.Seq
			if limit > 0 && len(out) >= limit {
				break
			}
		}

		if readerMember != nil && maxSeen > readerMember.LastReadSeq {
			readerMember.LastReadSeq = maxSeen
			readerMember.UpdatedAt = time.Now().Unix()
			rf.Members[reader] = *readerMember
			_ = writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
		}
		return nil
	})
	return out, headSeq, err
}

// Status returns the sorted live member roster, current board head seq, and plan.
func (s *Store) Status(swarmID string) ([]Member, int64, Plan, error) {
	var members []Member
	var headSeq int64
	var plan Plan
	err := s.withSwarmLock(swarmID, func(dir string) error {
		plan = readPlanUnlocked(dir)
		msgs, err := readBoardUnlocked(dir)
		if err != nil {
			return err
		}
		if len(msgs) > 0 {
			headSeq = msgs[len(msgs)-1].Seq
		}
		rf := readRosterUnlocked(dir)
		members = make([]Member, 0, len(rf.Members))
		for _, m := range rf.Members {
			members = append(members, m)
		}
		sort.Slice(members, func(i, j int) bool {
			return members[i].Name < members[j].Name
		})
		return nil
	})
	return members, headSeq, plan, err
}

// Wait parks an agent on the board until a matching post arrives, the swarm stops, or timeout expires.
func (s *Store) Wait(ctx context.Context, swarmID, agentName string, since int64, mentionsOnly bool, timeout time.Duration) ([]BoardMessage, int64, bool, error) {
	agent := strings.ToLower(SanitizeID(agentName))
	if agent == "" {
		return nil, 0, false, fmt.Errorf("agent_name is required for swarm_wait")
	}
	if timeout <= 0 {
		timeout = 30 * time.Second
	}
	if timeout > 120*time.Second {
		timeout = 120 * time.Second
	}
	parkedOn := "anything"
	if mentionsOnly {
		parkedOn = "mentions"
	}

	// Mark member as waiting/parked.
	_ = s.withSwarmLock(swarmID, func(dir string) error {
		rf := readRosterUnlocked(dir)
		if m, ok := rf.Members[agent]; ok {
			m.State = "waiting"
			m.ParkedOn = parkedOn
			m.ParkedSinceSeq = since
			m.UpdatedAt = time.Now().Unix()
			rf.Members[agent] = m
			return writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
		}
		return nil
	})

	defer func() {
		_ = s.UpdateMemberState(swarmID, agent, "working", "")
	}()

	deadline := time.NewTimer(timeout)
	defer deadline.Stop()
	ticker := time.NewTicker(150 * time.Millisecond)
	defer ticker.Stop()

	check := func() ([]BoardMessage, int64, bool, error) {
		msgs, head, err := s.Read(swarmID, agent, since, "", DefaultReadLimit)
		if err != nil {
			return nil, 0, false, err
		}
		_, _, plan, serr := s.Status(swarmID)
		if serr == nil && plan.Stopped {
			return msgs, head, true, nil
		}
		if len(msgs) == 0 {
			return nil, head, false, nil
		}
		if !mentionsOnly {
			var filtered []BoardMessage
			for _, m := range msgs {
				if m.Author != agent {
					filtered = append(filtered, m)
				}
			}
			if len(filtered) > 0 {
				return filtered, head, false, nil
			}
			return nil, head, false, nil
		}
		var matched []BoardMessage
		for _, m := range msgs {
			if m.Author == agent {
				continue
			}
			for _, mn := range m.Mentions {
				if mn == agent || mn == "all" {
					matched = append(matched, m)
					break
				}
			}
		}
		if len(matched) > 0 {
			return matched, head, false, nil
		}
		return nil, head, false, nil
	}

	if msgs, head, stopped, err := check(); err != nil || len(msgs) > 0 || stopped {
		return msgs, head, stopped, err
	}
	for {
		select {
		case <-ctx.Done():
			return nil, since, false, ctx.Err()
		case <-deadline.C:
			_, head, _ := s.Read(swarmID, "", since, "", 1)
			return nil, head, false, nil
		case <-ticker.C:
			if msgs, head, stopped, err := check(); err != nil || len(msgs) > 0 || stopped {
				return msgs, head, stopped, err
			}
		}
	}
}

// SetPlan writes or updates plan.json for the Swarm UI Overview.
func (s *Store) SetPlan(swarmID string, plan Plan) error {
	return s.withSwarmLock(swarmID, func(dir string) error {
		prev := readPlanUnlocked(dir)
		if plan.MaxMessages <= 0 {
			plan.MaxMessages = prev.MaxMessages
		}
		if plan.MaxWakesPerAgent <= 0 {
			plan.MaxWakesPerAgent = prev.MaxWakesPerAgent
		}
		if !plan.Stopped {
			plan.Stopped = prev.Stopped
			plan.StopReason = prev.StopReason
		}
		plan.UpdatedAt = time.Now().Unix()
		return writeJSONAtomic(filepath.Join(dir, "plan.json"), plan)
	})
}

// Stop marks the swarm as stopped and posts a final notice on the board.
func (s *Store) Stop(swarmID, author, reason string) error {
	author = strings.ToLower(SanitizeID(author))
	if author == "" {
		author = "user"
	}
	return s.withSwarmLock(swarmID, func(dir string) error {
		plan := readPlanUnlocked(dir)
		plan.Stopped = true
		plan.StopReason = strings.TrimSpace(reason)
		plan.UpdatedAt = time.Now().Unix()
		if err := writeJSONAtomic(filepath.Join(dir, "plan.json"), plan); err != nil {
			return err
		}
		rf := readRosterUnlocked(dir)
		now := time.Now().Unix()
		for k, m := range rf.Members {
			if m.State == "working" || m.State == "waiting" {
				m.State = "stopped"
				m.ParkedOn = ""
				m.UpdatedAt = now
				rf.Members[k] = m
			}
		}
		return writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
	})
}

// IncrementWake checks and increments an agent's wake count to prevent infinite wake loops.
func (s *Store) IncrementWake(swarmID, agentName string) (Member, error) {
	name := strings.ToLower(SanitizeID(agentName))
	var out Member
	err := s.withSwarmLock(swarmID, func(dir string) error {
		plan := readPlanUnlocked(dir)
		if plan.Stopped {
			return ErrSwarmStopped
		}
		rf := readRosterUnlocked(dir)
		m, ok := rf.Members[name]
		if !ok {
			return fmt.Errorf("agent %q not found in swarm %q", name, swarmID)
		}
		if m.WakeCount >= plan.MaxWakesPerAgent {
			return fmt.Errorf("%w (%d/%d for %s)", ErrWakeLimit, m.WakeCount, plan.MaxWakesPerAgent, name)
		}
		m.WakeCount++
		m.UpdatedAt = time.Now().Unix()
		rf.Members[name] = m
		out = m
		return writeJSONAtomic(filepath.Join(dir, "roster.json"), rf)
	})
	return out, err
}

// ActiveSlotsByProfile counts currently working/waiting agents across all non-stopped swarms per profile.
func (s *Store) ActiveSlotsByProfile() map[string]int {
	counts := make(map[string]int)
	entries, err := os.ReadDir(s.rootDir)
	if err != nil {
		return counts
	}
	now := time.Now()
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		dir := filepath.Join(s.rootDir, entry.Name())
		plan := readPlanUnlocked(dir)
		if plan.Stopped {
			continue
		}
		rf := readRosterUnlocked(dir)
		for _, m := range rf.Members {
			if m.State != "working" && m.State != "waiting" {
				continue
			}
			if m.UpdatedAt > 0 && now.Sub(time.Unix(m.UpdatedAt, 0)) > staleWorkingTTL {
				continue
			}
			prof := normalizeProfileName(m.Profile)
			counts[prof]++
		}
	}
	return counts
}

// Delete removes a swarm directory (plan, roster, board) from disk and returns its former members
// so callers can optionally delete associated agent conversations.
func (s *Store) Delete(swarmID string) ([]Member, error) {
	dir, err := s.swarmDir(swarmID)
	if err != nil {
		return nil, err
	}
	cleanRoot := filepath.Clean(s.rootDir)
	cleanDir := filepath.Clean(dir)
	if cleanDir == cleanRoot || !strings.HasPrefix(cleanDir, cleanRoot+string(os.PathSeparator)) {
		return nil, fmt.Errorf("invalid swarm directory: %q", swarmID)
	}
	rf := readRosterUnlocked(dir)
	members := make([]Member, 0, len(rf.Members))
	for _, m := range rf.Members {
		members = append(members, m)
	}
	if err := os.RemoveAll(cleanDir); err != nil {
		return nil, fmt.Errorf("remove swarm %q: %w", swarmID, err)
	}
	return members, nil
}

// CheckProfileCapacity enforces the hard 15-agent-per-profile cap (reserving 1 slot for the coordinator when local).
func (s *Store) CheckProfileCapacity(profile string, reserveCoordinator bool) (active int, limit int, err error) {
	prof := normalizeProfileName(profile)
	limit = MaxParallelPerProfile
	if reserveCoordinator {
		limit = MaxParallelPerProfile - 1 // 14 workers + 1 coordinator = 15 total
	}
	counts := s.ActiveSlotsByProfile()
	active = counts[prof]
	if active >= limit {
		return active, limit, fmt.Errorf("%w: profile=%s (%d/%d active)", ErrCapacityReached, prof, active, limit)
	}
	return active, limit, nil
}

// ListSwarms returns summaries of all known swarms sorted by most recently updated first.
func (s *Store) ListSwarms() ([]Summary, error) {
	entries, err := os.ReadDir(s.rootDir)
	if err != nil {
		if os.IsNotExist(err) {
			return nil, nil
		}
		return nil, err
	}
	out := make([]Summary, 0, len(entries))
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		id := entry.Name()
		members, head, plan, serr := s.Status(id)
		if serr != nil {
			continue
		}
		active := 0
		latest := plan.UpdatedAt
		for _, m := range members {
			if m.State == "working" || m.State == "waiting" {
				active++
			}
			if m.UpdatedAt > latest {
				latest = m.UpdatedAt
			}
		}
		out = append(out, Summary{
			SwarmID:       id,
			GoalTitle:     plan.Goal.Title,
			GoalLine:      plan.Goal.Line,
			HeadSeq:       head,
			ActiveMembers: active,
			TotalMembers:  len(members),
			Stopped:       plan.Stopped,
			UpdatedAt:     latest,
		})
	}
	sort.Slice(out, func(i, j int) bool {
		if out[i].UpdatedAt != out[j].UpdatedAt {
			return out[i].UpdatedAt > out[j].UpdatedAt
		}
		return out[i].SwarmID < out[j].SwarmID
	})
	return out, nil
}

// Snapshot returns the full swarm view for UI rendering and inspection.
func (s *Store) Snapshot(swarmID string, since int64, limit int) (*Snapshot, error) {
	members, head, plan, err := s.Status(swarmID)
	if err != nil {
		return nil, err
	}
	msgs, _, err := s.Read(swarmID, "", since, "*", limit)
	if err != nil {
		return nil, err
	}
	chSet := map[string]struct{}{"main": {}}
	var shots []ScreenshotRef
	for _, m := range msgs {
		if m.Channel != "" {
			chSet[m.Channel] = struct{}{}
		}
		shots = append(shots, m.Screenshots...)
	}
	for _, mem := range members {
		for _, ch := range mem.Channels {
			if ch != "" {
				chSet[ch] = struct{}{}
			}
		}
	}
	channels := make([]string, 0, len(chSet))
	for ch := range chSet {
		channels = append(channels, ch)
	}
	sort.Strings(channels)

	slotCounts := s.ActiveSlotsByProfile()
	slots := make(map[string]ProfileSlotInfo)
	totalActive := 0
	for prof, cnt := range slotCounts {
		slots[prof] = ProfileSlotInfo{
			Profile: prof,
			Active:  cnt,
			Limit:   MaxParallelPerProfile,
			Online:  true,
		}
		totalActive += cnt
	}
	for _, mem := range members {
		prof := normalizeProfileName(mem.Profile)
		if _, ok := slots[prof]; !ok {
			slots[prof] = ProfileSlotInfo{
				Profile: prof,
				Active:  slotCounts[prof],
				Limit:   MaxParallelPerProfile,
				Online:  true,
			}
		}
	}
	totalCap := len(slots) * MaxParallelPerProfile
	if totalCap == 0 {
		totalCap = MaxParallelPerProfile
	}

	return &Snapshot{
		SwarmID:       SanitizeID(swarmID),
		Plan:          plan,
		HeadSeq:       head,
		Members:       members,
		Messages:      msgs,
		Screenshots:   shots,
		Channels:      channels,
		ProfileSlots:  slots,
		TotalActive:   totalActive,
		TotalCapacity: totalCap,
	}, nil
}
