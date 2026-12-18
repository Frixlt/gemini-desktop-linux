package localapi

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
)

type acceptTosPayload struct {
	TosVersion   int32 `json:"tos_version"`
	TosVersionNo int64 `json:"tos_version_no"`
}

func (s *Server) handleGetTermsOfService(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	res, err := s.robinCli.GetTermsOfServiceVersion(r.Context())
	if err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, res)
}

func (s *Server) handleAcceptTermsOfService(w http.ResponseWriter, r *http.Request) {
	if !s.requireRobinClient(w) {
		return
	}
	var payload acceptTosPayload
	if r.Body != nil {
		if err := json.NewDecoder(io.LimitReader(r.Body, 1<<16)).Decode(&payload); err != nil && !errors.Is(err, io.EOF) {
			writeError(w, http.StatusBadRequest, err)
			return
		}
	}
	if err := s.robinCli.AcceptTermsOfService(r.Context(), payload.TosVersion, payload.TosVersionNo); err != nil {
		writeError(w, http.StatusBadGateway, err)
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"ok": true})
}
