package localapi

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"testing"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/tools"
)

func TestInspectorHTTPEndpoints(t *testing.T) {
	srv := NewServer(&config.Config{}, nil, t.TempDir()+"/sock")
	reg := tools.NewTaskRegistry()
	gs := tools.NewGoalsStoreWithBaseDir(t.TempDir())
	dt := tools.NewDiffTracker()
	srv.SetInspector(reg, gs, dt)

	acct := srv.activeAccountID()
	conv := "conv-api-1"

	canceled := false
	task := reg.StartTask(acct, conv, "build project", "go build ./...", "run_command", func() {
		canceled = true
	})
	reg.AppendLine(task.ID, "compiling...")
	reg.AppendLine(task.ID, "linking...")

	dt.Record(acct, conv, "/tmp/demo/main.go", "a\nb\n", "a\nc\nd\n")

	// 1. GET /api/conversations/{id}/tasks
	rec := httptest.NewRecorder()
	req := httptest.NewRequest(http.MethodGet, "/api/conversations/"+conv+"/tasks", nil)
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("GET tasks status=%d body=%s", rec.Code, rec.Body.String())
	}
	var tasksResp struct {
		Tasks []tools.TaskInfo `json:"tasks"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &tasksResp); err != nil {
		t.Fatal(err)
	}
	if len(tasksResp.Tasks) != 1 || tasksResp.Tasks[0].ID != task.ID {
		t.Fatalf("unexpected tasksResp: %+v", tasksResp)
	}

	// 2. GET /api/tasks/{task_id}/output
	rec = httptest.NewRecorder()
	req = httptest.NewRequest(http.MethodGet, "/api/tasks/"+task.ID+"/output", nil)
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("GET output status=%d body=%s", rec.Code, rec.Body.String())
	}
	var outResp struct {
		Task  tools.TaskInfo `json:"task"`
		Lines []string       `json:"lines"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &outResp); err != nil {
		t.Fatal(err)
	}
	if outResp.Task.ID != task.ID || len(outResp.Lines) != 2 || outResp.Lines[1] != "linking..." {
		t.Fatalf("unexpected outResp: %+v", outResp)
	}

	// 3. POST /api/tasks/{task_id}/cancel
	rec = httptest.NewRecorder()
	req = httptest.NewRequest(http.MethodPost, "/api/tasks/"+task.ID+"/cancel", nil)
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("POST cancel status=%d body=%s", rec.Code, rec.Body.String())
	}
	if !canceled {
		t.Fatalf("expected cancel callback to run")
	}

	// 4. PUT /api/conversations/{id}/goals
	payload, _ := json.Marshal(tools.GoalState{
		MainGoal:     "Add inspector API",
		AutoContinue: true,
		MaxAutoTurns: 4,
		Items: []tools.GoalItem{
			{Text: "Write endpoints", Status: "done", Source: "user"},
			{Text: "Add tests", Status: "in_progress", Source: "agent"},
		},
	})
	rec = httptest.NewRecorder()
	req = httptest.NewRequest(http.MethodPut, "/api/conversations/"+conv+"/goals", bytes.NewReader(payload))
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("PUT goals status=%d body=%s", rec.Code, rec.Body.String())
	}
	rawMD, err := os.ReadFile(gs.TaskMarkdownPath(acct, conv))
	if err != nil || !strings.Contains(string(rawMD), "- [x] Write endpoints") {
		t.Fatalf("expected task.md synced on PUT goals: err=%v md=%q", err, string(rawMD))
	}

	// 5. GET /api/conversations/{id}/goals
	rec = httptest.NewRecorder()
	req = httptest.NewRequest(http.MethodGet, "/api/conversations/"+conv+"/goals", nil)
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("GET goals status=%d body=%s", rec.Code, rec.Body.String())
	}
	var gotGoals tools.GoalState
	if err := json.Unmarshal(rec.Body.Bytes(), &gotGoals); err != nil {
		t.Fatal(err)
	}
	if gotGoals.MainGoal != "Add inspector API" || len(gotGoals.Items) != 2 {
		t.Fatalf("unexpected gotGoals: %+v", gotGoals)
	}

	// 6. GET /api/conversations/{id}/diffs
	rec = httptest.NewRecorder()
	req = httptest.NewRequest(http.MethodGet, "/api/conversations/"+conv+"/diffs", nil)
	srv.httpSrv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("GET diffs status=%d body=%s", rec.Code, rec.Body.String())
	}
	var diffsResp struct {
		Files        []tools.FileDiffEntry `json:"files"`
		TotalAdded   int                   `json:"total_added"`
		TotalRemoved int                   `json:"total_removed"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &diffsResp); err != nil {
		t.Fatal(err)
	}
	if len(diffsResp.Files) != 1 || diffsResp.TotalAdded != 2 || diffsResp.TotalRemoved != 1 {
		t.Fatalf("unexpected diffsResp: %+v", diffsResp)
	}
}
