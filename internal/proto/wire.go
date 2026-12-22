package proto

import (
	"encoding/binary"
	"fmt"
	"math"
	"sort"
	"time"
)

// Protobuf wire types and safety limits
const (
	WireVarint  = 0
	WireFixed64 = 1
	WireBytes   = 2
	WireFixed32 = 5

	maxStructDepth   = 64
	maxProtoFieldNum = 536870911 // (1<<29) - 1, standard maximum Protobuf field number
	maxFieldsPerMsg  = 100000
)

// Builder is a lightweight buffer for manual Protobuf serialization.
type Builder struct {
	buf []byte
}

func NewBuilder() *Builder {
	return &Builder{}
}

func (b *Builder) Bytes() []byte {
	return b.buf
}

func (b *Builder) AppendTag(fieldNum uint32, wireType uint8) {
	b.AppendVarint((uint64(fieldNum) << 3) | uint64(wireType))
}

func (b *Builder) AppendVarint(v uint64) {
	var tmp [10]byte
	n := binary.PutUvarint(tmp[:], v)
	b.buf = append(b.buf, tmp[:n]...)
}

func (b *Builder) AppendInt32(fieldNum uint32, v int32) {
	if v == 0 {
		return
	}
	b.AppendTag(fieldNum, WireVarint)
	b.AppendVarint(uint64(int64(v)))
}

func (b *Builder) AppendInt32Always(fieldNum uint32, v int32) {
	b.AppendTag(fieldNum, WireVarint)
	b.AppendVarint(uint64(int64(v)))
}

func (b *Builder) AppendInt64(fieldNum uint32, v int64) {
	if v == 0 {
		return
	}
	b.AppendTag(fieldNum, WireVarint)
	b.AppendVarint(uint64(v))
}

func (b *Builder) AppendInt64Always(fieldNum uint32, v int64) {
	b.AppendTag(fieldNum, WireVarint)
	b.AppendVarint(uint64(v))
}

func (b *Builder) AppendBool(fieldNum uint32, v bool) {
	if !v {
		return
	}
	b.AppendTag(fieldNum, WireVarint)
	b.AppendVarint(1)
}

func (b *Builder) AppendBoolAlways(fieldNum uint32, v bool) {
	b.AppendTag(fieldNum, WireVarint)
	if v {
		b.AppendVarint(1)
	} else {
		b.AppendVarint(0)
	}
}

func (b *Builder) AppendFixed32(fieldNum uint32, v uint32) {
	b.AppendTag(fieldNum, WireFixed32)
	var tmp [4]byte
	binary.LittleEndian.PutUint32(tmp[:], v)
	b.buf = append(b.buf, tmp[:]...)
}

func (b *Builder) AppendFixed64(fieldNum uint32, v uint64) {
	b.AppendTag(fieldNum, WireFixed64)
	var tmp [8]byte
	binary.LittleEndian.PutUint64(tmp[:], v)
	b.buf = append(b.buf, tmp[:]...)
}

func (b *Builder) AppendFloat64(fieldNum uint32, v float64) {
	b.AppendFixed64(fieldNum, math.Float64bits(v))
}

func (b *Builder) AppendString(fieldNum uint32, s string) {
	if s == "" {
		return
	}
	b.AppendBytes(fieldNum, []byte(s))
}

func (b *Builder) AppendStringAlways(fieldNum uint32, s string) {
	b.AppendTag(fieldNum, WireBytes)
	b.AppendVarint(uint64(len(s)))
	b.buf = append(b.buf, s...)
}

func (b *Builder) AppendBytes(fieldNum uint32, data []byte) {
	if len(data) == 0 {
		return
	}
	b.AppendTag(fieldNum, WireBytes)
	b.AppendVarint(uint64(len(data)))
	b.buf = append(b.buf, data...)
}

func (b *Builder) AppendMessage(fieldNum uint32, msg []byte) {
	b.AppendTag(fieldNum, WireBytes)
	b.AppendVarint(uint64(len(msg)))
	b.buf = append(b.buf, msg...)
}

// Field represents a single decoded Protobuf field.
type Field struct {
	Num      uint32
	WireType uint8
	Varint   uint64
	Fixed64  uint64
	Fixed32  uint32
	Bytes    []byte
}

func (f Field) String() string {
	return string(f.Bytes)
}

// ParseFields parses a Protobuf byte slice into a list of fields.
func ParseFields(data []byte) ([]Field, error) {
	var out []Field
	i := 0
	for i < len(data) {
		if len(out) >= maxFieldsPerMsg {
			return out, fmt.Errorf("exceeded maximum fields per message (%d)", maxFieldsPerMsg)
		}
		tag, n := binary.Uvarint(data[i:])
		if n <= 0 {
			return out, fmt.Errorf("invalid protobuf tag varint (offset=%d)", i)
		}
		i += n
		fieldNum64 := tag >> 3
		if fieldNum64 == 0 || fieldNum64 > maxProtoFieldNum {
			return out, fmt.Errorf("invalid protobuf field number=%d (offset=%d)", fieldNum64, i-n)
		}
		fieldNum := uint32(fieldNum64)
		wireType := uint8(tag & 0x07)

		switch wireType {
		case WireVarint:
			val, vn := binary.Uvarint(data[i:])
			if vn <= 0 {
				return out, fmt.Errorf("invalid varint value (field=%d, offset=%d)", fieldNum, i)
			}
			i += vn
			out = append(out, Field{Num: fieldNum, WireType: wireType, Varint: val})
		case WireFixed64:
			if i+8 > len(data) {
				return out, fmt.Errorf("invalid fixed64 length (field=%d)", fieldNum)
			}
			val := binary.LittleEndian.Uint64(data[i : i+8])
			i += 8
			out = append(out, Field{Num: fieldNum, WireType: wireType, Fixed64: val})
		case WireBytes:
			length, ln := binary.Uvarint(data[i:])
			if ln <= 0 || length > uint64(len(data)-i-ln) {
				return out, fmt.Errorf("invalid bytes length (field=%d, len=%d)", fieldNum, length)
			}
			i += ln
			b := data[i : i+int(length)]
			i += int(length)
			out = append(out, Field{Num: fieldNum, WireType: wireType, Bytes: b})
		case WireFixed32:
			if i+4 > len(data) {
				return out, fmt.Errorf("invalid fixed32 length (field=%d)", fieldNum)
			}
			val := binary.LittleEndian.Uint32(data[i : i+4])
			i += 4
			out = append(out, Field{Num: fieldNum, WireType: wireType, Fixed32: val})
		default:
			return out, fmt.Errorf("unsupported wireType=%d (field=%d)", wireType, fieldNum)
		}
	}
	return out, nil
}

// EncodeTimestamp encodes a google.protobuf.Timestamp message.
func EncodeTimestamp(t time.Time) []byte {
	b := NewBuilder()
	b.AppendInt64(1, t.Unix())
	b.AppendInt32(2, int32(t.Nanosecond()))
	return b.Bytes()
}

// EncodeStruct serializes a Go map[string]any as a google.protobuf.Struct.
func EncodeStruct(m map[string]any) []byte {
	b := NewBuilder()
	keys := make([]string, 0, len(m))
	for k := range m {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		entry := NewBuilder()
		entry.AppendStringAlways(1, k)
		entry.AppendMessage(2, EncodeValue(m[k]))
		b.AppendMessage(1, entry.Bytes())
	}
	return b.Bytes()
}

// EncodeValue serializes an arbitrary Go value as a google.protobuf.Value.
func EncodeValue(v any) []byte {
	b := NewBuilder()
	if v == nil {
		b.AppendInt32Always(1, 0) // null_value = 0
		return b.Bytes()
	}
	switch val := v.(type) {
	case bool:
		b.AppendBoolAlways(4, val)
	case int:
		b.AppendFloat64(2, float64(val))
	case int32:
		b.AppendFloat64(2, float64(val))
	case int64:
		b.AppendFloat64(2, float64(val))
	case float64:
		b.AppendFloat64(2, val)
	case float32:
		b.AppendFloat64(2, float64(val))
	case string:
		b.AppendStringAlways(3, val)
	case map[string]any:
		b.AppendMessage(5, EncodeStruct(val))
	case []any:
		list := NewBuilder()
		for _, item := range val {
			list.AppendMessage(1, EncodeValue(item))
		}
		b.AppendMessage(6, list.Bytes())
	case []string:
		list := NewBuilder()
		for _, item := range val {
			list.AppendMessage(1, EncodeValue(item))
		}
		b.AppendMessage(6, list.Bytes())
	case []map[string]any:
		list := NewBuilder()
		for _, item := range val {
			list.AppendMessage(1, EncodeValue(item))
		}
		b.AppendMessage(6, list.Bytes())
	default:
		b.AppendStringAlways(3, fmt.Sprintf("%v", val))
	}
	return b.Bytes()
}

// DecodeStruct decodes google.protobuf.Struct bytes into a map[string]any.
func DecodeStruct(data []byte) map[string]any {
	return decodeStructDepth(data, 0)
}

func decodeStructDepth(data []byte, depth int) map[string]any {
	out := make(map[string]any)
	if depth >= maxStructDepth {
		return out
	}
	fields, err := ParseFields(data)
	if err != nil {
		return out
	}
	for _, f := range fields {
		if f.Num == 1 && f.WireType == WireBytes {
			entryFields, err := ParseFields(f.Bytes)
			if err != nil {
				continue
			}
			var key string
			var val any
			for _, ef := range entryFields {
				if ef.Num == 1 && ef.WireType == WireBytes {
					key = string(ef.Bytes)
				} else if ef.Num == 2 && ef.WireType == WireBytes {
					val = decodeValueDepth(ef.Bytes, depth)
				}
			}
			if key != "" {
				out[key] = val
			}
		}
	}
	return out
}

// DecodeValue decodes google.protobuf.Value bytes into a Go value.
func DecodeValue(data []byte) any {
	return decodeValueDepth(data, 0)
}

func decodeValueDepth(data []byte, depth int) any {
	if depth >= maxStructDepth {
		return nil
	}
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	for _, f := range fields {
		switch f.Num {
		case 1: // null_value
			return nil
		case 2: // number_value (double)
			return math.Float64frombits(f.Fixed64)
		case 3: // string_value
			return string(f.Bytes)
		case 4: // bool_value
			return f.Varint != 0
		case 5: // struct_value
			return decodeStructDepth(f.Bytes, depth+1)
		case 6: // list_value
			if depth+1 >= maxStructDepth {
				return nil
			}
			var list []any
			lf, _ := ParseFields(f.Bytes)
			for _, item := range lf {
				if item.Num == 1 && item.WireType == WireBytes {
					list = append(list, decodeValueDepth(item.Bytes, depth+1))
				}
			}
			return list
		}
	}
	return nil
}

// SchemaType enum (google.ai.generativelanguage.v1beta.Type)
const (
	TypeUnspecified int32 = 0
	TypeString      int32 = 1
	TypeNumber      int32 = 2
	TypeInteger     int32 = 3
	TypeBoolean     int32 = 4
	TypeArray       int32 = 5
	TypeObject      int32 = 6
)

// SchemaDef represents google.ai.generativelanguage.v1beta.Schema.
type SchemaDef struct {
	Type        int32
	Description string
	Nullable    bool
	Enum        []string
	Items       *SchemaDef
	Properties  map[string]*SchemaDef
	Required    []string
}

// EncodeSchema serializes according to google.ai.generativelanguage.v1beta.Schema field numbers.
func EncodeSchema(s *SchemaDef) []byte {
	if s == nil {
		return nil
	}
	b := NewBuilder()
	b.AppendInt32(1, s.Type)
	// Field 2 is format; misaligned field numbers cause the server to reject tool calls.
	b.AppendString(3, s.Description)
	b.AppendBool(4, s.Nullable)
	for _, e := range s.Enum {
		b.AppendString(5, e)
	}
	if s.Items != nil {
		b.AppendMessage(6, EncodeSchema(s.Items))
	}
	if len(s.Properties) > 0 {
		keys := make([]string, 0, len(s.Properties))
		for k := range s.Properties {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		for _, k := range keys {
			entry := NewBuilder()
			entry.AppendStringAlways(1, k)
			entry.AppendMessage(2, EncodeSchema(s.Properties[k]))
			b.AppendMessage(7, entry.Bytes())
		}
	}
	for _, r := range s.Required {
		b.AppendString(8, r)
	}
	return b.Bytes()
}

// FunctionDecl represents Assistant_Lamda_V2_FunctionCalling_FunctionDeclaration.
type FunctionDecl struct {
	Name        string
	Description string
	Parameters  *SchemaDef
}
