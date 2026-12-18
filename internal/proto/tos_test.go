package proto

import (
	"testing"
	"time"
)

func TestEncodeGetTermsOfServiceVersionRequest(t *testing.T) {
	meta := EncodeChatRequestMetadata("ru-RU", "Europe/Moscow", "DEV-1")
	raw := EncodeGetTermsOfServiceVersionRequest("ru-RU", meta)

	fields, err := ParseFields(raw)
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	var gotLang string
	var gotMeta []byte
	for _, f := range fields {
		switch f.Number {
		case 1:
			gotLang = f.String()
		case 2:
			gotMeta = f.Bytes
		}
	}
	if gotLang != "ru-RU" {
		t.Fatalf("language_code = %q, want %q", gotLang, "ru-RU")
	}
	if len(gotMeta) == 0 {
		t.Fatal("request_metadata missing")
	}
}

func TestDecodeGetTermsOfServiceVersionResponse(t *testing.T) {
	sec := NewBuilder()
	sec.AppendString(1, "Gemini works with other services")
	sec.AppendString(2, "Paragraph one.")
	sec.AppendString(2, "Paragraph two.")

	td := NewBuilder()
	td.AppendString(1, "Welcome to Gemini")
	td.AppendString(2, "Your personal AI assistant.")
	td.AppendMessage(3, sec.Bytes())
	td.AppendString(4, "Our Terms and Privacy Notice apply.")
	td.AppendString(5, "https://support.google.com/gemini?p=privacy_notice")

	resp := NewBuilder()
	resp.AppendInt32(1, 9)
	resp.AppendInt64(2, 9)
	resp.AppendMessage(3, td.Bytes())

	got, err := DecodeGetTermsOfServiceVersionResponse(resp.Bytes())
	if err != nil {
		t.Fatalf("DecodeGetTermsOfServiceVersionResponse failed: %v", err)
	}
	if got.TosVersion != 9 || got.TosVersionNo != 9 {
		t.Fatalf("version mismatch: %+v", got)
	}
	if got.TosData == nil {
		t.Fatal("expected non-nil TosData")
	}
	if got.TosData.Title != "Welcome to Gemini" || len(got.TosData.Sections) != 1 || len(got.TosData.Sections[0].Paragraphs) != 2 {
		t.Fatalf("unexpected TosData: %+v", got.TosData)
	}
	if got.TosData.RobinPrivacyURL != "https://support.google.com/gemini?p=privacy_notice" {
		t.Fatalf("unexpected privacy url: %q", got.TosData.RobinPrivacyURL)
	}
}

func TestEncodeAcceptTermsOfServiceRequest(t *testing.T) {
	meta := EncodeChatRequestMetadata("ru-RU", "Europe/Moscow", "DEV-1")
	ts := time.Date(2026, 12, 18, 4, 0, 0, 0, time.UTC)
	raw := EncodeAcceptTermsOfServiceRequest(AcceptTermsOfServiceParams{
		TosVersion:   9,
		TosVersionNo: 9,
		LanguageCode: "ru-RU",
		UserAgent:    "grpc-c++/1.62.0 grpc-objc/1.62.0",
		ClientType:   ClientTypeMacOS,
		RequestMeta:  meta,
		ConsentTime:  ts,
	})

	fields, err := ParseFields(raw)
	if err != nil {
		t.Fatalf("ParseFields failed: %v", err)
	}
	seen := map[uint32]Field{}
	for _, f := range fields {
		seen[f.Number] = f
	}
	if seen[1].Varint != 9 {
		t.Fatalf("tos_version = %d, want 9", seen[1].Varint)
	}
	if seen[2].String() != "ru-RU" {
		t.Fatalf("language_code = %q, want ru-RU", seen[2].String())
	}
	if seen[4].String() != "grpc-c++/1.62.0 grpc-objc/1.62.0" {
		t.Fatalf("user_agent = %q", seen[4].String())
	}
	if int32(seen[5].Varint) != ClientTypeMacOS {
		t.Fatalf("client_type = %d, want %d", seen[5].Varint, ClientTypeMacOS)
	}
	if int64(seen[6].Varint) != 9 {
		t.Fatalf("tos_version_no = %d, want 9", seen[6].Varint)
	}
	if len(seen[7].Bytes) == 0 {
		t.Fatal("request_metadata missing")
	}
	if len(seen[10].Bytes) == 0 {
		t.Fatal("consent_time missing")
	}
}
