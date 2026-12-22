package proto

import (
	"strings"
)

func decodeVegaTaskRun(data []byte) (VegaTaskRun, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return VegaTaskRun{}, false
	}
	var r VegaTaskRun
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				r.RunID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireBytes {
				r.TaskID = strings.TrimSpace(string(f.Bytes))
			}
		case 3:
			if f.WireType == WireVarint {
				r.Revision = int64(f.Varint)
			}
		case 4:
			if f.WireType == WireBytes {
				r.Title = strings.TrimSpace(string(f.Bytes))
			}
		case 5:
			if f.WireType == WireVarint {
				r.Recurring = f.Varint != 0
			}
		case 6:
			if f.WireType == WireVarint {
				r.State = int32(f.Varint)
			}
		case 7: // VegaActivityStatus (1: kind, 2: text)
			if f.WireType == WireBytes {
				af, _ := ParseFields(f.Bytes)
				for _, a := range af {
					switch a.Num {
					case 1:
						if a.WireType == WireVarint {
							r.ActivityKind = int32(a.Varint)
						}
					case 2:
						if a.WireType == WireBytes {
							r.ActivityText = strings.TrimSpace(string(a.Bytes))
						}
					}
				}
			}
		case 8:
			if f.WireType == WireBytes {
				r.Summary = strings.TrimSpace(string(f.Bytes))
			}
		case 9:
			if f.WireType == WireBytes {
				if pi := decodeVegaPendingInput(f.Bytes); pi != nil {
					r.PendingInput = pi
				}
			}
		case 11:
			if f.WireType == WireBytes {
				r.CreatedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 12:
			if f.WireType == WireBytes {
				r.StartedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 13:
			if f.WireType == WireBytes {
				r.EndedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 14:
			if f.WireType == WireBytes {
				r.UpdatedUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 15:
			if f.WireType == WireBytes {
				if st, ok := decodeVegaTrajectoryStep(f.Bytes); ok {
					r.Steps = append(r.Steps, st)
				}
			}
		case 18:
			if f.WireType == WireVarint {
				r.PrimaryKind = int32(f.Varint)
			}
		case 101:
			if f.WireType == WireBytes {
				r.ConversationID = strings.TrimSpace(string(f.Bytes))
			}
		case 103:
			if f.WireType == WireVarint {
				r.Source = int32(f.Varint)
			}
		case 106:
			if f.WireType == WireVarint {
				r.CanRetry = f.Varint != 0
			}
		case 107:
			if f.WireType == WireBytes {
				r.SourceConversationID = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	r.StateLabel = VegaRunStateLabel(r.State)
	if r.RunID == "" && r.Title == "" {
		return VegaTaskRun{}, false
	}
	return r, true
}

func decodeVegaTrajectoryStep(data []byte) (VegaTrajectoryStep, bool) {
	fields, err := ParseFields(data)
	if err != nil {
		return VegaTrajectoryStep{}, false
	}
	var st VegaTrajectoryStep
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireVarint {
				st.State = int32(f.Varint)
			}
		case 2:
			if f.WireType == WireBytes {
				st.TimestampUnix = decodeTimestampSeconds(f.Bytes)
			}
		case 3:
			if f.WireType == WireBytes {
				st.Text = strings.TrimSpace(string(f.Bytes))
			}
		case 101:
			if f.WireType == WireVarint {
				st.Kind = int32(f.Varint)
			}
		case 102:
			if f.WireType == WireBytes {
				st.Detail = strings.TrimSpace(string(f.Bytes))
			}
		case 103:
			if f.WireType == WireBytes {
				st.NarrationMarkdown = strings.TrimSpace(string(f.Bytes))
			}
		case 104:
			if f.WireType == WireBytes {
				st.IconHint = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	st.StateLabel = VegaStepStateLabel(st.State)
	if st.Text == "" && st.Detail == "" && st.NarrationMarkdown == "" {
		return VegaTrajectoryStep{}, false
	}
	return st, true
}

func decodeVegaPendingInput(data []byte) *VegaPendingInput {
	fields, err := ParseFields(data)
	if err != nil {
		return nil
	}
	var pi VegaPendingInput
	for _, f := range fields {
		switch f.Num {
		case 1:
			if f.WireType == WireBytes {
				pi.InputID = strings.TrimSpace(string(f.Bytes))
			}
		case 2:
			if f.WireType == WireBytes {
				pi.ActionChipLabel = strings.TrimSpace(string(f.Bytes))
			}
		case 3: // VegaChoiceInput (2: prompt, 3: options, 4: allow_free_text)
			if f.WireType == WireBytes {
				cf, _ := ParseFields(f.Bytes)
				for _, c := range cf {
					switch c.Num {
					case 2:
						if c.WireType == WireBytes {
							pi.Prompt = strings.TrimSpace(string(c.Bytes))
						}
					case 3:
						if c.WireType == WireBytes {
							of, _ := ParseFields(c.Bytes)
							var opt VegaChoiceOption
							for _, o := range of {
								if o.WireType != WireBytes {
									continue
								}
								switch o.Num {
								case 1:
									opt.OptionID = strings.TrimSpace(string(o.Bytes))
								case 2:
									opt.Label = strings.TrimSpace(string(o.Bytes))
								case 3:
									opt.Subtitle = strings.TrimSpace(string(o.Bytes))
								}
							}
							if opt.OptionID != "" || opt.Label != "" {
								pi.Options = append(pi.Options, opt)
							}
						}
					case 4:
						if c.WireType == WireVarint {
							pi.AllowFreeText = c.Varint != 0
						}
					}
				}
			}
		case 4: // VegaReviewInput (1: heading, 3: confirm_label)
			if f.WireType == WireBytes {
				rf, _ := ParseFields(f.Bytes)
				for _, rv := range rf {
					if rv.WireType != WireBytes {
						continue
					}
					switch rv.Num {
					case 1:
						pi.ReviewHeading = strings.TrimSpace(string(rv.Bytes))
					case 3:
						pi.ConfirmLabel = strings.TrimSpace(string(rv.Bytes))
					}
				}
			}
		case 5:
			if f.WireType == WireBytes {
				pi.PendingHash = strings.TrimSpace(string(f.Bytes))
			}
		}
	}
	if pi.InputID == "" && pi.Prompt == "" && pi.ReviewHeading == "" {
		return nil
	}
	return &pi
}
