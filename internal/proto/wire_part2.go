package proto

import (
	"strings"
	"time"
)

func EncodeFunctionDecl(fn FunctionDecl) []byte {
	b := NewBuilder()
	b.AppendString(1, fn.Name)
	b.AppendString(2, fn.Description)
	if fn.Parameters != nil {
		b.AppendMessage(3, EncodeSchema(fn.Parameters))
	}
	return b.Bytes()
}

// EncodeRequestMetadata creates RequestMetadata (0xa017e90) compatible with RobinNotifyService/RobinService.
func EncodeRequestMetadata(locale, timeZone, appVersion, sessionID, deviceID string) []byte {
	logMeta := NewBuilder()
	if deviceID != "" {
		logMeta.AppendString(17, strings.ToUpper(deviceID)) // device_id
	}

	b := NewBuilder()
	if locale != "" {
		loc := NewBuilder()
		loc.AppendString(1, locale)
		b.AppendMessage(2, loc.Bytes()) // interface_locale
	}
	b.AppendMessage(3, logMeta.Bytes()) // logging_metadata
	b.AppendInt32(4, ClientTypeMacOS)   // client_type = 21 (macOS)
	b.AppendInt32(5, UISourceFullScreen)
	if locale != "" {
		b.AppendString(7, locale) // language_code
	}
	if timeZone != "" {
		tz := NewBuilder()
		tz.AppendString(1, timeZone)
		b.AppendMessage(19, tz.Bytes()) // time_zone
	}
	return b.Bytes()
}

// BootstrapFileInfo represents DesktopDeviceInfo.BootstrapFile.
type BootstrapFileInfo struct {
	Filename         string
	LastModifiedTime time.Time
	Content          string
}

// BundledMcpToolInfo represents DesktopDeviceInfo.BundledMcpServer.BundledMcpTool.
type BundledMcpToolInfo struct {
	Name       string
	SchemaHash int32
}

// BundledMcpServerInfo represents DesktopDeviceInfo.BundledMcpServer.
type BundledMcpServerInfo struct {
	ServerID        string
	Enabled         bool
	ManifestVersion int64
	Tools           []BundledMcpToolInfo
}

// SkillDeclarationInfo represents DesktopDeviceInfo.SkillDeclaration (field 11).
// Observed Gemini.app 1.150.3.1601 ASTPSkillDeclaration schema:
//
//	1: string skill_namespace
//	2: string name
//	3: string description
//	4: string content
type SkillDeclarationInfo struct {
	SkillNamespace string
	Name           string
	Description    string
	Content        string
}

// DesktopDeviceParams holds parameters for constructing Assistant_Proactive_DesktopDeviceInfo.
type DesktopDeviceParams struct {
	DeviceID          string
	DeviceName        string
	ToolDeclarations  []FunctionDecl
	ConnectedFolders  []string
	BootstrapFiles    []BootstrapFileInfo
	BundledMcp        []BundledMcpServerInfo
	SkillDeclarations []SkillDeclarationInfo
	// ComputerUse controls whether Computer Use tool capabilities are advertised.
	ComputerUse bool
}

// Computer Use Capability IDs (observed in Gemini.app 1.159.4.1815).
const (
	capabilityCUAVisualTools          = 492
	capabilityCUAPointerPrimitives    = 548
	capabilityCUAProactiveTakeControl = 631
)

// EncodeDesktopDeviceInfo encodes an Assistant_Proactive_DesktopDeviceInfo message.
func EncodeDesktopDeviceInfo(p DesktopDeviceParams) []byte {
	b := NewBuilder()
	b.AppendString(1, p.DeviceName)
	for _, decl := range p.ToolDeclarations {
		b.AppendMessage(2, EncodeFunctionDecl(decl))
	}
	for _, folder := range p.ConnectedFolders {
		fb := NewBuilder()
		fb.AppendString(1, folder)
		b.AppendMessage(3, fb.Bytes())
	}
	for _, bf := range p.BootstrapFiles {
		bb := NewBuilder()
		bb.AppendString(1, bf.Filename)
		if !bf.LastModifiedTime.IsZero() {
			bb.AppendMessage(2, EncodeTimestamp(bf.LastModifiedTime))
		}
		bb.AppendString(3, bf.Content)
		b.AppendMessage(4, bb.Bytes())
	}
	b.AppendMessage(5, EncodeTimestamp(time.Now().UTC()))
	b.AppendString(6, p.DeviceID)

	// 7: supported_client_capabilities (observed macOS Gemini.app capability ID list)
	caps := []int32{379, 467, 451, 506, 524, 453}
	if p.ComputerUse {
		caps = append(caps, capabilityCUAVisualTools, capabilityCUAPointerPrimitives, capabilityCUAProactiveTakeControl)
	}
	for _, capID := range caps {
		b.AppendInt32(7, capID)
	}
	b.AppendBool(8, true) // enable_remote_command = true

	// 9: consent { 1: find_folders_consented = true, 2: network_access_policy = 3 (ALWAYS) }
	consent := NewBuilder()
	consent.AppendBool(1, true)
	consent.AppendInt32(2, 3)
	b.AppendMessage(9, consent.Bytes())

	// 10: bundled_mcp_servers { 1: server_id, 2: manifest_version(int64)/enabled, 3: repeated tools { 1: name, 2: schema_hash } }
	for _, srv := range p.BundledMcp {
		sb := NewBuilder()
		sb.AppendString(1, srv.ServerID)
		if srv.ManifestVersion > 0 {
			sb.AppendInt64(2, srv.ManifestVersion)
		} else {
			sb.AppendBool(2, srv.Enabled)
		}
		for _, tool := range srv.Tools {
			tb := NewBuilder()
			tb.AppendString(1, tool.Name)
			tb.AppendInt32(2, tool.SchemaHash)
			sb.AppendMessage(3, tb.Bytes())
		}
		b.AppendMessage(10, sb.Bytes())
	}

	// 11: skill_declarations { 1: skill_namespace, 2: name, 3: description, 4: content }
	for _, sk := range p.SkillDeclarations {
		if strings.TrimSpace(sk.Name) == "" {
			continue
		}
		skb := NewBuilder()
		skb.AppendString(1, sk.SkillNamespace)
		skb.AppendString(2, sk.Name)
		skb.AppendString(3, sk.Description)
		skb.AppendString(4, sk.Content)
		b.AppendMessage(11, skb.Bytes())
	}
	return b.Bytes()
}

// EncodeRegisterDeviceRequest encodes Assistant_Mobile_Robin_Notify_RegisterDeviceRequest (0x9835b80).
func EncodeRegisterDeviceRequest(reqMeta []byte, appVersion string, desktopInfo []byte) []byte {
	devInfo := NewBuilder()
	devInfo.AppendString(1, appVersion)

	b := NewBuilder()
	if len(reqMeta) > 0 {
		b.AppendMessage(1, reqMeta)
	}
	b.AppendMessage(4, devInfo.Bytes())
	b.AppendMessage(5, desktopInfo)
	b.AppendInt32(6, 9) // target_surface = GEMINI_MACOS (9)
	return b.Bytes()
}

// RegisterDeviceResult holds the decoded RegisterDeviceResponse.
type RegisterDeviceResult struct {
	FCMToken        string
	TargetSurface   int32
	DeviceID        string
	DeliveryAddress string
	AppVersion      string
}

// DecodeRegisterDeviceResponse parses RegisterDeviceResponse (0x9835b80).
func DecodeRegisterDeviceResponse(data []byte) (*RegisterDeviceResult, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	res := &RegisterDeviceResult{}
	for _, f := range fields {
		switch f.Num {
		case 2:
			res.FCMToken = string(f.Bytes)
		case 3: // device_registration
			regFields, _ := ParseFields(f.Bytes)
			for _, rf := range regFields {
				switch rf.Num {
				case 1:
					res.TargetSurface = int32(rf.Varint)
				case 2:
					res.DeviceID = string(rf.Bytes)
				case 3:
					res.DeliveryAddress = string(rf.Bytes)
				case 4:
					res.AppVersion = string(rf.Bytes)
				}
			}
		}
	}
	return res, nil
}

// EncodeUnregisterDeviceRequest encodes Assistant_Mobile_Robin_Notify_UnregisterDeviceRequest.
func EncodeUnregisterDeviceRequest(reqMeta []byte, deviceID string) []byte {
	b := NewBuilder()
	if len(reqMeta) > 0 {
		b.AppendMessage(1, reqMeta)
	}
	b.AppendInt32(4, 9) // target_surface = GEMINI_MACOS (9)
	b.AppendString(5, deviceID)
	return b.Bytes()
}

// EncodeListDevicesRequest encodes Assistant_Mobile_Robin_Notify_ListDevicesRequest (0x982e450).
func EncodeListDevicesRequest(reqMeta []byte) []byte {
	b := NewBuilder()
	if len(reqMeta) > 0 {
		b.AppendMessage(1, reqMeta)
	}
	b.AppendInt32(4, 9) // target_surfaces = [GEMINI_MACOS (9)]
	return b.Bytes()
}

// RemoteDeviceType enum constants
const (
	RemoteDeviceTypeUnspecified int32 = 0
	RemoteDeviceTypeMacOS       int32 = 1
	RemoteDeviceTypeAndroid     int32 = 2
)

// RegisteredDeviceSummary is a single device summary from ListDevicesResponse.
type RegisteredDeviceSummary struct {
	DeliveryToken  string
	DeviceID       string
	DeviceName     string
	RemoteEnabled  bool
	ToolCount      int
	Folders        []string
	RawDesktopInfo []byte `json:"-"`
}

// DecodeListDevicesResponse parses ListDevicesResponse.
func DecodeListDevicesResponse(data []byte) ([]RegisteredDeviceSummary, error) {
	fields, err := ParseFields(data)
	if err != nil {
		return nil, err
	}
	var out []RegisteredDeviceSummary
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			dev := RegisteredDeviceSummary{}
			df, _ := ParseFields(f.Bytes)
			for _, d := range df {
				switch d.Num {
				case 1:
					dev.DeliveryToken = string(d.Bytes)
				case 2: // desktop_device_info
					dev.RawDesktopInfo = append([]byte(nil), d.Bytes...)
					infoFields, _ := ParseFields(d.Bytes)
					for _, inf := range infoFields {
						switch inf.Num {
						case 1:
							dev.DeviceName = string(inf.Bytes)
						case 2:
							dev.ToolCount++
						case 3:
							ff, _ := ParseFields(inf.Bytes)
							for _, folderField := range ff {
								if folderField.Num == 1 {
									dev.Folders = append(dev.Folders, string(folderField.Bytes))
								}
							}
						case 6:
							dev.DeviceID = string(inf.Bytes)
						case 8:
							dev.RemoteEnabled = inf.Varint != 0
						}
					}
				}
			}
			out = append(out, dev)
		}
	}
	return out, nil
}

// EncodeReportClientPresenceRequest encodes ReportClientPresenceRequest (0x9e26340).
// Field 1: string focused_conversation_id, Field 2: bool is_visible, Field 3: RequestMetadata request_metadata
func EncodeReportClientPresenceRequest(reqMeta []byte, focusedConversationID string) []byte {
	b := NewBuilder()
	if focusedConversationID != "" {
		b.AppendString(1, focusedConversationID)
	}
	b.AppendBool(2, true) // is_visible = true
	if len(reqMeta) > 0 {
		b.AppendMessage(3, reqMeta)
	}
	return b.Bytes()
}

// EncodeRemoteToolConnectRequest encodes an ExecuteRemoteToolsRequest (connect) message.
func EncodeRemoteToolConnectRequest(reqMeta []byte, sessionRoutingKey, deviceID, routingToken string) []byte {
	conn := NewBuilder()
	conn.AppendString(1, sessionRoutingKey)
	conn.AppendString(2, strings.ToUpper(deviceID))
	conn.AppendString(3, routingToken)

	b := NewBuilder()
	b.AppendMessage(1, conn.Bytes())
	if len(reqMeta) > 0 {
		b.AppendMessage(4, reqMeta)
	}
	return b.Bytes()
}

// AttachmentInput holds attachment data for FunctionResponse.attachments (UserQueryAttachment).
type AttachmentInput struct {
	BlobID     string
	FileType   int32
	MimeType   string
	FileSource int32
	Name       string
}

// FunctionResponseInput is the input for ClientFunctionCallResult.FunctionResponse.
type FunctionResponseInput struct {
	Name        string
	ID          string
	Response    map[string]any
	Attachments []AttachmentInput
	UIState     string
}

// EncodeRemoteToolResultRequest encodes an ExecuteRemoteToolsRequest (tool_result) message.
func EncodeRemoteToolResultRequest(reqMeta []byte, responses []FunctionResponseInput) []byte {
	resBuilder := NewBuilder()
	for _, r := range responses {
		fr := NewBuilder()
		fr.AppendString(1, r.Name)
		fr.AppendString(2, r.ID)
		if r.Response != nil {
			fr.AppendMessage(3, EncodeStruct(r.Response))
		}
		for _, att := range r.Attachments {
			blob := NewBuilder()
			blob.AppendString(1, att.BlobID)
			blob.AppendInt32(2, att.FileType)
			blob.AppendString(3, att.MimeType)
			blob.AppendInt32(4, att.FileSource)

			uqa := NewBuilder()
			uqa.AppendMessage(1, blob.Bytes())
			uqa.AppendString(2, att.Name)
			fr.AppendMessage(4, uqa.Bytes())
		}
		if r.UIState != "" {
			fr.AppendString(5, r.UIState)
		}
		resBuilder.AppendMessage(1, fr.Bytes())
	}

	b := NewBuilder()
	b.AppendMessage(2, resBuilder.Bytes())
	if len(reqMeta) > 0 {
		b.AppendMessage(4, reqMeta)
	}
	return b.Bytes()
}

// EncodeRemoteToolFailureRequest encodes an ExecuteRemoteToolsRequest (tool_failure) message.
func EncodeRemoteToolFailureRequest(reqMeta []byte, callID, errMsg string, errCode int32) []byte {
	fail := NewBuilder()
	fail.AppendString(1, callID)
	fail.AppendString(2, errMsg)
	fail.AppendInt32(3, errCode)

	b := NewBuilder()
	b.AppendMessage(3, fail.Bytes())
	if len(reqMeta) > 0 {
		b.AppendMessage(4, reqMeta)
	}
	return b.Bytes()
}

// RemoteFunctionCall represents a single tool call dispatched by the server.
type RemoteFunctionCall struct {
	Name string
	ID   string
	Args map[string]any
}

// RemoteToolServerEvent holds the decoded ExecuteRemoteToolsResponse.
type RemoteToolServerEvent struct {
	ConnectAck       bool
	Connected        bool
	SessionID        string
	FunctionCalls    []RemoteFunctionCall
	SessionComplete  bool
	ConversationID   string
	IsLocalExecution bool
}
