#![allow(unused_imports)]
use super::*;

use std::path::PathBuf;

use iced::{Size, window};
use iced_test::Simulator;
use serde::de::DeserializeOwned;
use serde_json::json;

use crate::i18n::Locale;
use crate::theme::{AppTheme, ThemeMode, font_regular};
use crate::{ActiveSection, App, ChatMessage};


/// When `GEMINI_UI_LIVE_E2E_DIR` is set, connects to the live daemon socket and
/// clicks each button via `iced_test::Simulator` to verify emitted messages,
/// state transitions, and rendering.
#[test]
pub(super) fn agent_click_and_live_server_verification() {
    let Ok(dir_str) = std::env::var("GEMINI_UI_LIVE_E2E_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir_str);
    std::fs::create_dir_all(&dir).expect("create E2E output directory");

    let save_shot = |app: &App, name: &str| {
        let settings = iced_test::core::Settings {
            default_font: font_regular(),
            ..iced_test::core::Settings::default()
        };
        let mut sim = Simulator::with_size(
            settings,
            Size::new(WINDOW.0, WINDOW.1),
            app.view(window::Id::unique()),
        );
        let snapshot = sim.snapshot(&app.cached_iced_theme).expect("render");
        let path = dir.join(format!("{name}-tiny-skia.png"));
        let _ = std::fs::remove_file(&path);
        snapshot.matches_image(path).expect("save PNG");
    };

    let click_label = |app: &mut App, label: &str| -> Vec<crate::Message> {
        let settings = iced_test::core::Settings {
            default_font: font_regular(),
            ..iced_test::core::Settings::default()
        };
        let mut sim = Simulator::with_size(
            settings,
            Size::new(WINDOW.0, WINDOW.1),
            app.view(window::Id::unique()),
        );
        sim.click(label)
            .unwrap_or_else(|e| panic!("failed to click '{label}': {e:?}"));
        let msgs: Vec<crate::Message> = sim.into_messages().collect();
        assert!(!msgs.is_empty(), "no messages emitted after clicking '{label}'");
        msgs
    };

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");

    let (mut app, _) = App::new(true);
    app.locale = Locale::En;
    app.theme_mode = ThemeMode::Dark;
    app.palette = AppTheme::load_with_mode(ThemeMode::Dark, false);
    app.cached_iced_theme = app.palette.to_iced_theme();
    app.window_width = WINDOW.0;
    app.window_height = WINDOW.1;
    app.daemon_connected = true;
    app.daemon_connecting = false;
    app.daemon_label = "Connected".into();

    // 0) Load initial conversation list from the live server
    let convs = rt
        .block_on(crate::ipc::list_conversations(20))
        .expect("fetch live conversation list");
    let _ = app.update(crate::Message::ConversationsLoaded(Ok(convs.clone())));
    save_shot(&app, "01-initial-home");

    // 1) Click sidebar 'Agent' button -> verify OpenAgentMonothread is emitted
    let msgs = click_label(&mut app, "Agent");
    assert!(
        msgs.iter()
            .any(|m| matches!(m, crate::Message::OpenAgentMonothread)),
        "OpenAgentMonothread not emitted: {msgs:?}"
    );
    for m in msgs {
        let _ = app.update(m);
    }
    assert!(app.active_conv_is_monothread);
    assert!(app.loading_history);

    // Load live Monothread conversation
    let mono = rt
        .block_on(crate::ipc::get_agent_monothread(
            String::new(),
            30,
            String::new(),
        ))
        .expect("fetch live Monothread");
    let mono_turns_count = mono.turns.len();
    let seq = app.conv_load_seq;
    let _ = app.update(crate::Message::AgentMonothreadLoaded(
        seq,
        Ok(Box::new(mono)),
    ));
    assert!(!app.loading_history);
    assert!(app.active_conv_is_monothread);
    assert!(!app.messages.is_empty(), "Monothread messages are empty");
    println!("[E2E] Agent click -> loaded & rendered {mono_turns_count} Monothread turns");
    save_shot(&app, "02-agent-monothread-live");

    // 2) Verify toggling Agent tasks (Vega) panel & clicking Stop
    let sample_runs: Vec<crate::ipc::VegaTaskRun> = de(json!([{
        "run_id": "run_test_1",
        "task_id": "task_test_1",
        "revision": 3,
        "title": "Background repository check",
        "state": 2,
        "state_label": "running",
        "activity_text": "Checking release notes"
    }]));
    let _ = app.update(crate::Message::AgentRunsLoaded(Ok(sample_runs)));
    let toggle_msgs = click_label(&mut app, "Agent tasks (1)");
    assert!(
        toggle_msgs
            .iter()
            .any(|m| matches!(m, crate::Message::ToggleAgentRunsPanel)),
        "ToggleAgentRunsPanel not emitted"
    );
    for m in toggle_msgs {
        let _ = app.update(m);
    }
    assert!(app.agent_runs_open);
    save_shot(&app, "03-agent-runs-panel-open");

    let stop_msgs = click_label(&mut app, "Stop");
    assert!(
        stop_msgs.iter().any(|m| matches!(
            m,
            crate::Message::ApplyAgentTaskAction { action, .. } if action == "stop_run"
        )),
        "ApplyAgentTaskAction(stop_run) not emitted"
    );
    println!("[E2E] Verified Agent tasks toggle & Stop button clicks");

    // 3) Click sidebar 'New chat' button -> verify Monothread state is cleared
    let new_chat_msgs = click_label(&mut app, "New chat");
    assert!(
        new_chat_msgs
            .iter()
            .any(|m| matches!(m, crate::Message::NewChat)),
        "NewChat not emitted"
    );
    for m in new_chat_msgs {
        let _ = app.update(m);
    }
    assert!(!app.active_conv_is_monothread);
    assert!(!app.agent_runs_open);
    assert!(app.messages.is_empty());
    save_shot(&app, "04-back-to-new-chat");

    // 4) Click a normal conversation -> verify SelectConversation + live turn loading
    if let Some(first) = convs.conversations.first() {
        let cid = first.conversation_id.clone();
        let _ = app.update(crate::Message::SelectConversation(
            cid.clone(),
            first.title.clone(),
        ));
        assert!(!app.active_conv_is_monothread);
        let turns = rt
            .block_on(crate::ipc::list_turns(cid.clone(), 20))
            .expect("fetch regular conversation turns");
        let seq2 = app.conv_load_seq;
        let _ = app.update(crate::Message::TurnsLoaded(seq2, cid, Ok(turns)));
        save_shot(&app, "05-normal-conversation-live");
        println!("[E2E] Verified regular conversation selection and switching");
    }
}
#[test]
pub(super) fn math_chat_wrap_snapshot() {
    if out_dir().is_none() {
        return;
    }
    pub(super) const PROB_MSG: &str = r#"Вот полный разбор **Задачи 4** точно в том виде, как она даётся на бланке КР1 — со всеми формулировками пунктов **(a)–(e)** и чистовым решением.

## Условие задачи (5 баллов, формат КР1)

Оля и Максим независимо друг от друга генерируют пароль из **$20$ символов**. Каждый символ выбирается равновероятно из $5$ букв $\{A, B, C, D, E\}$. Все символы (и на разных позициях, и у разных людей) выбираются независимо друг от друга. Затем они сравнивают пароли. Требуется найти **матожидание и дисперсию числа совпадений** (совпадением считается случай, когда у Оли и Максима на одной и той же позиции стоит одна и та же буква).

## Полное решение по пунктам

### Пункт (a) [1 балл]
**Что просят в бланке:** *«Пусть $\xi_j$ — $j$-я буква у Оли, $\eta_j$ — $j$-я буква у Максима. Напишите событие совпадения букв на $j$-й позиции через функцию-индикатор и эти случайные величины.»*  
**Что это значит:** индикатор $I(\xi_j = \eta_j)$ равен $1$, когда буквы совпали, и $0$, когда не совпали. Само событие «совпали» — это просто запись, что индикатор равен единице.

**Решение:**
$$\{I(\xi_j = \eta_j) = 1\}.$$

### Пункт (b) [1 балл]
**Что просят в бланке:** *«Найдите вероятность того, что $j$-е буквы у них совпадают.»*  
**Что это значит:** посчитать $P(\xi_j = \eta_j)$ для одной фиксированной позиции $j$.

**Решение:** совпасть можно по букве $A$, **ИЛИ** по $B$, **ИЛИ** по $C$, **ИЛИ** по $D$, **ИЛИ** по $E$ (это $5$ непересекающихся событий). Для каждой конкретной буквы $k$ по независимости $P(\xi_j = k, \eta_j = k) = P(\xi_j = k)\,P(\eta_j = k) = \frac{1}{5} \cdot \frac{1}{5} = \left(\frac{1}{5}\right)^2$. Складываем все $5$ вариантов:
$$P(\xi_j = \eta_j) = \sum_{k \in \{A,B,C,D,E\}} P(\xi_j = k, \eta_j = k) = 5 \cdot \left(\frac{1}{5}\right)^2 = \frac{5}{25} = \frac{1}{5}.$$

### Пункт (e) [1 балл]
**Что просят в бланке:** *«Ответьте теперь на вопрос, заданный в задаче.»*  
**Что это значит:** подставить $n = 20$ и $p = \frac{1}{5}$ в готовые формулы $EX = np$ и $\text{Var}\,X = np(1 - p)$.

**Решение:**
$$EX = 20 \cdot \frac{1}{5} = 4, \qquad \text{Var}\,X = 20 \cdot \frac{1}{5} \cdot \left(1 - \frac{1}{5}\right) = 4 \cdot \frac{4}{5} = \frac{16}{5} = 3{,}2.$$
"#;

    let mut app = sample_app(ThemeMode::Dark);
    app.locale = Locale::Ru;
    app.active_conv_id = Some("c1".into());
    app.active_title = "Задача 4".into();
    app.messages.push(ChatMessage::model(
        PROB_MSG.into(),
        String::new(),
        "Гелий".into(),
    ));
    shoot_sized(
        app.view(window::Id::unique()),
        (1230.0, 1400.0),
        &app.cached_iced_theme,
        "math-wrap-1230",
    );
    app.window_width = 860.0;
    app.window_height = 1200.0;
    shoot_sized(
        app.view(window::Id::unique()),
        (860.0, 1200.0),
        &app.cached_iced_theme,
        "math-wrap-860",
    );
}

#[test]
pub(super) fn swarm_hive_demo_snapshot() {
    if out_dir().is_none() || !wanted("swarm-hive-demo") {
        return;
    }
    let mut app = sample_app(ThemeMode::Dark);
    app.swarm.open = true;
    app.swarm.demo_mode = true;
    app.swarm.replay_active = true;
    app.swarm.replay_cursor = 3.45;
    app.swarm.active_tab = crate::swarm_panel::SwarmTab::Hive;
    app.swarm.anim_phase = 1.85;
    app.window_width = 1120.0;
    app.window_height = 820.0;
    shoot_sized(
        app.view(window::Id::unique()),
        (1120.0, 820.0),
        &app.cached_iced_theme,
        "swarm-hive-demo-dark",
    );
}

#[test]
pub(super) fn swarm_board_markdown_latex_snapshot() {
    if out_dir().is_none() || !wanted("swarm-board-md") {
        return;
    }
    let mut app = sample_app(ThemeMode::Dark);
    app.swarm.open = true;
    app.swarm.active_tab = crate::swarm_panel::SwarmTab::Board;
    app.swarm.selected_swarm_id = Some("work-md-test".to_string());
    let mut snap = crate::swarm_viz::build_demo_snapshot(0.0);
    snap.swarm_id = "work-md-test".to_string();
    snap.messages = vec![
        crate::ipc_swarm::SwarmBoardMessage {
            seq: 11,
            author: "pelvis_fixer".to_string(),
            profile: "default".to_string(),
            channel: "main".to_string(),
            text: "@integrator Готова правка **`fp4`** в `runs/sonnet_v1/patches/final_polish.py`:\n\n1. Профиль огибающей для $t \\in [0.14, 0.60]$:\n$$\\Delta r(t) = +14.0\\,\\text{mm} \\cdot \\exp\\!\\left(-\\frac{(t - 0.24)^2}{2\\sigma^2}\\right)$$\n2. Результаты локального прогона:\n- **Unit**: **93/93 OK**\n- `SI110` (`front_kick_110`): **$2 \\to 0$** (при $\\sigma = 0.11$)\n- `BOW95`: **`6.25 mm`** ($\\le 7.50\\,\\text{mm}$)".to_string(),
            mentions: vec!["integrator".to_string()],
            timestamp: 1_760_000_000,
            screenshots: vec![],
        },
        crate::ipc_swarm::SwarmBoardMessage {
            seq: 13,
            author: "integrator".to_string(),
            profile: "default".to_string(),
            channel: "main".to_string(),
            text: "### Сводка QA v7 (`fp4`)\n\n| Метрика | Было | Стало |\n| --- | --- | --- |\n| `shaft_bow_mm` | 12 | **0** |\n| `intersection_pairs` | 7 | **0** |\n| `thigh_profile` | 381 | **173** |".to_string(),
            mentions: vec!["pelvis_fixer".to_string()],
            timestamp: 1_760_000_060,
            screenshots: vec![],
        },
    ];
    snap.head_seq = 13;
    app.swarm.ingest_snapshot_events(&snap);
    app.swarm.snapshot = Some(snap);
    app.window_width = 1120.0;
    app.window_height = 820.0;
    shoot_sized(
        app.view(window::Id::unique()),
        (1120.0, 820.0),
        &app.cached_iced_theme,
        "swarm-board-md-dark",
    );
}

