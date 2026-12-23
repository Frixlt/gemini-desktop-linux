package localapi

import (
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"strconv"
	"strings"

	"github.com/sam/gemini-remote-linux/internal/config"
	"github.com/sam/gemini-remote-linux/internal/swarm"
)

func (s *Server) registerSwarmRoutes(mux *http.ServeMux) {
	mux.HandleFunc("GET /v1/swarms", s.handleListSwarms)
	mux.HandleFunc("GET /v1/swarms/{id}", s.handleGetSwarmSnapshot)
	mux.HandleFunc("POST /v1/swarms/{id}/post", s.handlePostSwarmMessage)
	mux.HandleFunc("POST /v1/swarms/{id}/stop", s.handleStopSwarm)
	mux.HandleFunc("POST /v1/swarms/{id}/delete", s.handleDeleteSwarm)
}

func (s *Server) handleListSwarms(w http.ResponseWriter, r *http.Request) {
	store := swarm.NewStore("")
	items, err := store.ListSwarms()
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	if items == nil {
		items = []swarm.Summary{}
	}
	profiles := swarm.DiscoverProfiles(store, false)
	if profiles == nil {
		profiles = []swarm.ProfileEndpoint{}
	}
	totalActive, totalCap := 0, 0
	for _, p := range profiles {
		if p.Online {
			totalActive += p.ActiveSlots
			totalCap += p.Limit
		}
	}
	if totalCap == 0 {
		totalCap = swarm.MaxParallelPerProfile
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"swarms":               items,
		"profiles":             profiles,
		"total_active_slots":   totalActive,
		"total_capacity_slots": totalCap,
		"max_per_profile":      swarm.MaxParallelPerProfile,
	})
}

func (s *Server) handleGetSwarmSnapshot(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, errors.New("swarm id is required"))
		return
	}
	var since int64
	if raw := strings.TrimSpace(r.URL.Query().Get("since")); raw != "" {
		if v, err := strconv.ParseInt(raw, 10, 64); err == nil && v >= 0 {
			since = v
		}
	}
	limit := 0
	if raw := strings.TrimSpace(r.URL.Query().Get("limit")); raw != "" {
		if v, err := strconv.Atoi(raw); err == nil && v >= 0 {
			limit = v
		}
	}
	store := swarm.NewStore("")
	snap, err := store.Snapshot(id, since, limit)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	profiles := swarm.DiscoverProfiles(store, false)
	if len(profiles) > 0 {
		slots := make(map[string]swarm.ProfileSlotInfo, len(profiles))
		totalActive, totalCap := 0, 0
		for _, p := range profiles {
			slots[p.Profile] = swarm.ProfileSlotInfo{
				Profile: p.Profile,
				Active:  p.ActiveSlots,
				Limit:   p.Limit,
				Online:  p.Online,
			}
			if p.Online {
				totalActive += p.ActiveSlots
				totalCap += p.Limit
			}
		}
		snap.ProfileSlots = slots
		snap.TotalActive = totalActive
		if totalCap > 0 {
			snap.TotalCapacity = totalCap
		}
	}
	writeJSON(w, http.StatusOK, snap)
}

func (s *Server) handlePostSwarmMessage(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, errors.New("swarm id is required"))
		return
	}
	var req struct {
		Author  string `json:"author"`
		Channel string `json:"channel"`
		Text    string `json:"text"`
	}
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 256<<10)).Decode(&req); err != nil {
		writeError(w, http.StatusBadRequest, fmt.Errorf("invalid json: %w", err))
		return
	}
	author := strings.TrimSpace(req.Author)
	if author == "" {
		author = "user"
	}
	prof := strings.TrimSpace(config.ActiveProfile())
	if prof == "" {
		prof = "default"
	}
	store := swarm.NewStore("")
	msg, mentions, err := store.Post(id, author, prof, req.Channel, req.Text)
	if err != nil {
		writeError(w, http.StatusBadRequest, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"ok":       true,
		"message":  msg,
		"mentions": mentions,
	})
}

func (s *Server) handleStopSwarm(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, errors.New("swarm id is required"))
		return
	}
	var req struct {
		Reason string `json:"reason"`
	}
	_ = json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10)).Decode(&req)
	store := swarm.NewStore("")
	if err := store.Stop(id, "user", req.Reason); err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true, "stopped": true})
}

func (s *Server) handleDeleteSwarm(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimSpace(r.PathValue("id"))
	if id == "" {
		writeError(w, http.StatusBadRequest, errors.New("swarm id is required"))
		return
	}
	var req struct {
		DeleteChats bool `json:"delete_chats"`
	}
	_ = json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10)).Decode(&req)

	store := swarm.NewStore("")
	members, err := store.Delete(id)
	if err != nil {
		writeError(w, http.StatusInternalServerError, err)
		return
	}

	deletedChats := 0
	failedChats := 0
	if req.DeleteChats {
		localProf := strings.TrimSpace(config.ActiveProfile())
		if localProf == "" {
			localProf = "default"
		}
		seen := make(map[string]struct{}, len(members))
		for _, m := range members {
			cid := strings.TrimSpace(m.ConversationID)
			if cid == "" {
				continue
			}
			prof := strings.TrimSpace(m.Profile)
			if prof == "" {
				prof = "default"
			}
			key := prof + ":" + cid
			if _, dup := seen[key]; dup {
				continue
			}
			seen[key] = struct{}{}

			var delErr error
			if prof == localProf {
				if s.robinCli != nil {
					delErr = s.robinCli.DeleteConversation(r.Context(), cid)
				} else {
					delErr = errors.New("local robin client unavailable")
				}
			} else {
				sock, serr := config.SocketPathForProfile(prof)
				if serr != nil || sock == "" {
					delErr = fmt.Errorf("socket for profile %s unavailable", prof)
				} else {
					delErr = swarm.RemoteDeleteConversation(r.Context(), sock, cid)
				}
			}
			if delErr != nil {
				failedChats++
			} else {
				deletedChats++
			}
		}
	}

	writeJSON(w, http.StatusOK, map[string]any{
		"ok":            true,
		"swarm_id":      id,
		"deleted_chats": deletedChats,
		"failed_chats":  failedChats,
	})
}
