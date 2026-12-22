package proto

import (
	"fmt"
	"strings"
	"time"
)

// =========================================================================
// Gemini.app macOS Terms of Service Protobuf Codec
//   - GetTermsOfServiceVersion (assistant.mobile.robin.GetTermsOfServiceVersionRequest/Response)
//   - AcceptTermsOfService     (assistant.mobile.robin.AcceptTermsOfServiceRequest/Response)
// =========================================================================

// TosSection represents a single section inside assistant.mobile.robin.TosData.
//
//	1: string heading
//	2: repeated string paragraphs
type TosSection struct {
	Heading    string   `json:"heading,omitempty"`
	Paragraphs []string `json:"paragraphs,omitempty"`
}

// TosData represents assistant.mobile.robin.TosData.
//
//	1: string title
//	2: string title_paragraph
//	3: repeated TosSection sections
//	4: string short_form_tos_text
//	5: string robin_privacy_url
type TosData struct {
	Title            string       `json:"title,omitempty"`
	TitleParagraph   string       `json:"title_paragraph,omitempty"`
	Sections         []TosSection `json:"sections,omitempty"`
	ShortFormTosText string       `json:"short_form_tos_text,omitempty"`
	RobinPrivacyURL  string       `json:"robin_privacy_url,omitempty"`
}

// TermsOfServiceVersionResult is the decoded assistant.mobile.robin.GetTermsOfServiceVersionResponse.
//
//	1: TosVersion tos_version (enum / int32)
//	2: int64 tos_version_no
//	3: TosData tos_data
//	4: ResponseMetadata response_metadata
//	5: StringsResponse strings_response
type TermsOfServiceVersionResult struct {
	TosVersion   int32    `json:"tos_version,omitempty"`
	TosVersionNo int64    `json:"tos_version_no,omitempty"`
	TosData      *TosData `json:"tos_data,omitempty"`
}

// AcceptTermsOfServiceParams holds fields for assistant.mobile.robin.AcceptTermsOfServiceRequest.
type AcceptTermsOfServiceParams struct {
	TosVersion     int32
	TosVersionNo   int64
	LanguageCode   string
	UserAgent      string
	ClientType     int32
	RequestMeta    []byte
	ConsentTime    time.Time
	AuditRenderTok string
}

// EncodeGetTermsOfServiceVersionRequest encodes assistant.mobile.robin.GetTermsOfServiceVersionRequest.
//
//	1: string language_code
//	2: RequestMetadata request_metadata
func EncodeGetTermsOfServiceVersionRequest(languageCode string, metadata []byte) []byte {
	b := NewBuilder()
	if strings.TrimSpace(languageCode) != "" {
		b.AppendString(1, strings.TrimSpace(languageCode))
	}
	if len(metadata) > 0 {
		b.AppendMessage(2, metadata)
	}
	return b.Bytes()
}

// DecodeGetTermsOfServiceVersionResponse decodes assistant.mobile.robin.GetTermsOfServiceVersionResponse.
func DecodeGetTermsOfServiceVersionResponse(data []byte) (*TermsOfServiceVersionResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, fmt.Errorf("failed to parse GetTermsOfServiceVersionResponse: %w", err)
	}
	res := &TermsOfServiceVersionResult{}
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireVarint {
				res.TosVersion = int32(f.Varint)
			}
		case 2:
			if f.WireType == WireVarint {
				res.TosVersionNo = int64(f.Varint)
			}
		case 3:
			if f.WireType == WireBytes {
				if td := decodeTosData(f.Bytes); td != nil {
					res.TosData = td
				}
			}
		}
	}
	return res, nil
}

func decodeTosData(data []byte) *TosData {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var td TosData
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				td.Title = strings.TrimSpace(f.String())
			}
		case 2:
			if f.WireType == WireBytes {
				td.TitleParagraph = strings.TrimSpace(f.String())
			}
		case 3:
			if f.WireType == WireBytes {
				if sec := decodeTosSection(f.Bytes); sec != nil {
					td.Sections = append(td.Sections, *sec)
				}
			}
		case 4:
			if f.WireType == WireBytes {
				td.ShortFormTosText = strings.TrimSpace(f.String())
			}
		case 5:
			if f.WireType == WireBytes {
				td.RobinPrivacyURL = strings.TrimSpace(f.String())
			}
		}
	}
	if td.Title == "" && td.TitleParagraph == "" && len(td.Sections) == 0 && td.ShortFormTosText == "" && td.RobinPrivacyURL == "" {
		return nil
	}
	return &td
}

func decodeTosSection(data []byte) *TosSection {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var sec TosSection
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				sec.Heading = strings.TrimSpace(f.String())
			}
		case 2:
			if f.WireType == WireBytes {
				if p := strings.TrimSpace(f.String()); p != "" {
					sec.Paragraphs = append(sec.Paragraphs, p)
				}
			}
		}
	}
	if sec.Heading == "" && len(sec.Paragraphs) == 0 {
		return nil
	}
	return &sec
}

// EncodeAcceptTermsOfServiceRequest encodes assistant.mobile.robin.AcceptTermsOfServiceRequest.
//
//	1: TosVersion tos_version (enum / int32)
//	2: string language_code
//	3: string audit_render_data_token
//	4: string user_agent
//	5: ClientType client_type (enum / int32, e.g. ClientTypeMacOS = 21)
//	6: int64 tos_version_no (oneof tos_version_info)
//	7: RequestMetadata request_metadata
//	10: google.protobuf.Timestamp consent_time
func EncodeAcceptTermsOfServiceRequest(p AcceptTermsOfServiceParams) []byte {
	b := NewBuilder()
	if p.TosVersion > 0 {
		b.AppendInt32(1, p.TosVersion)
	}
	if lang := strings.TrimSpace(p.LanguageCode); lang != "" {
		b.AppendString(2, lang)
	}
	if tok := strings.TrimSpace(p.AuditRenderTok); tok != "" {
		b.AppendString(3, tok)
	}
	if ua := strings.TrimSpace(p.UserAgent); ua != "" {
		b.AppendString(4, ua)
	}
	clientType := p.ClientType
	if clientType == 0 {
		clientType = ClientTypeMacOS
	}
	b.AppendInt32(5, clientType)
	if p.TosVersionNo > 0 {
		b.AppendInt64(6, p.TosVersionNo)
	}
	if len(p.RequestMeta) > 0 {
		b.AppendMessage(7, p.RequestMeta)
	}
	if !p.ConsentTime.IsZero() {
		b.AppendMessage(10, EncodeTimestamp(p.ConsentTime.UTC()))
	}
	return b.Bytes()
}
