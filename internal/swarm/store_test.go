package swarm

import (
	"context"
	"errors"
	"fmt"
	"testing"
	"time"
)

func TestStoreBoardPostReadWaitAndMentions(t *testing.T) {
	store := NewStore(t.TempDir())
	const sid = "team-modeling"

	if err := store.UpsertMember(sid, Member{
		Name:     "retopo",
		Role:     "Retopology",
		Profile:  "default",
		Channels: []string{"main", "mesh"},
		State:    "working",
	}); err != nil {
		t.Fatalf("UpsertMember retopo: %v", err)
	}
	if err := store.UpsertMember(sid, Member{
		Name:     "rigging",
		Role:     "Rigging",
		Profile:  "2",
		Channels: []string{"main", "rig"},
		State:    "working",
	}); err != nil {
		t.Fatalf("UpsertMember rigging: %v", err)
	}

	msg, mentions, err := store.Post(sid, "retopo", "default", "mesh", "Готово! @rigging проверь веки\nScreenshot: /tmp/face.png | Clean eye loop")
	if err != nil {
		t.Fatalf("Post: %v", err)
	}
	if msg.Seq != 1 || len(mentions) != 1 || mentions[0] != "rigging" {
		t.Fatalf("unexpected post result: msg=%+v mentions=%v", msg, mentions)
	}
	if len(msg.Screenshots) != 1 || msg.Screenshots[0].Path != "/tmp/face.png" {
		t.Fatalf("expected parsed screenshot, got %+v", msg.Screenshots)
	}

	// rigging should receive direct @mention even from #mesh channel.
	got, head, err := store.Read(sid, "rigging", 0, "", 50)
	if err != nil {
		t.Fatalf("Read: %v", err)
	}
	if head != 1 || len(got) != 1 || got[0].Seq != 1 {
		t.Fatalf("unexpected read: head=%d got=%+v", head, got)
	}

	// Wait wakes immediately when another post mentions rigging.
	waitDone := make(chan []BoardMessage, 1)
	go func() {
		msgs, _, _, _ := store.Wait(context.Background(), sid, "rigging", 1, true, 3*time.Second)
		waitDone <- msgs
	}()
	time.Sleep(100 * time.Millisecond)
	if _, _, err := store.Post(sid, "retopo", "default", "main", "@rigging обновил веса"); err != nil {
		t.Fatalf("Post 2: %v", err)
	}
	select {
	case woken := <-waitDone:
		if len(woken) != 1 || woken[0].Seq != 2 {
			t.Fatalf("unexpected woken messages: %+v", woken)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("swarm_wait did not wake up on @mention")
	}
}

func TestProfileCapacityLimit15AndCrossAccount(t *testing.T) {
	store := NewStore(t.TempDir())
	for i := 1; i <= 14; i++ {
		if err := store.UpsertMember("sw1", Member{
			Name:    fmt.Sprintf("w%d", i),
			Profile: "default",
			State:   "working",
		}); err != nil {
			t.Fatalf("UpsertMember %d: %v", i, err)
		}
	}

	// With local coordinator reserved: 14 workers + 1 coordinator = 15 -> 15th worker blocked.
	if active, limit, err := store.CheckProfileCapacity("default", true); !errors.Is(err, ErrCapacityReached) || active != 14 || limit != 14 {
		t.Fatalf("expected ErrCapacityReached(14/14), got active=%d limit=%d err=%v", active, limit, err)
	}

	// External orchestrator (Antigravity / ChatGPT): all 15 slots available -> 14 < 15 allowed!
	if active, limit, err := store.CheckProfileCapacity("default", false); err != nil || active != 14 || limit != 15 {
		t.Fatalf("expected external orchestrator to allow 15th slot, got active=%d limit=%d err=%v", active, limit, err)
	}

	// Profile "2" has independent 15-slot pool.
	if active, limit, err := store.CheckProfileCapacity("2", false); err != nil || active != 0 || limit != 15 {
		t.Fatalf("expected profile 2 free (0/15), got active=%d limit=%d err=%v", active, limit, err)
	}
}

func TestWakeLimitAndStopGuardrail(t *testing.T) {
	store := NewStore(t.TempDir())
	const sid = "sw-guard"
	_ = store.SetPlan(sid, Plan{
		Goal:             PlanGoal{Title: "Test guardrails", Line: "Check wake & stop"},
		MaxWakesPerAgent: 2,
	})
	_ = store.UpsertMember(sid, Member{Name: "a1", Profile: "default", State: "waiting"})

	if _, err := store.IncrementWake(sid, "a1"); err != nil {
		t.Fatalf("wake 1 failed: %v", err)
	}
	if _, err := store.IncrementWake(sid, "a1"); err != nil {
		t.Fatalf("wake 2 failed: %v", err)
	}
	if _, err := store.IncrementWake(sid, "a1"); !errors.Is(err, ErrWakeLimit) {
		t.Fatalf("expected ErrWakeLimit on 3rd wake, got %v", err)
	}

	if err := store.Stop(sid, "user", "done"); err != nil {
		t.Fatalf("Stop failed: %v", err)
	}
	if _, _, err := store.Post(sid, "a1", "default", "main", "after stop"); !errors.Is(err, ErrSwarmStopped) {
		t.Fatalf("expected ErrSwarmStopped after Stop, got %v", err)
	}
}

func TestParseProfileListAndNormalization(t *testing.T) {
	if got := NormalizeProfileName("1"); got != "default" {
		t.Fatalf("expected 1 -> default, got %q", got)
	}
	got := ParseProfileList("1, 3, 4, default, auto")
	want := []string{"default", "3", "4"}
	if len(got) != len(want) {
		t.Fatalf("unexpected parsed profiles: %v", got)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("profile[%d]=%q, want %q", i, got[i], want[i])
		}
	}
}
