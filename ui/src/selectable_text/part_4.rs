#![allow(unused_imports)]
use super::*;
use std::borrow::Cow;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use iced::advanced::clipboard::{Clipboard, Kind as ClipboardKind};
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::text::{
    self, Alignment, Hit, LineHeight, Paragraph as _, Shaping, Span, Wrapping,
};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Shell, Text};
use iced::alignment;
use iced::keyboard::{self, Key};
use iced::mouse;
use iced::{
    Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Renderer, Size, Theme,
    Vector,
};


impl<'a, Link, Message> From<SelectableRich<'a, Link, Message>> for Element<'a, Message>
where
    Link: Clone + 'static,
    Message: 'a,
{
    fn from(widget: SelectableRich<'a, Link, Message>) -> Self {
        Element::new(widget)
    }
}
/// Transparent wrapper around a scrollable container (`chat_scroll`) that records
/// the untranslated viewport-local cursor position on left mouse release so the
/// floating "Ask Gemini" pill appears directly under the user's cursor / selection
/// regardless of scroll offset or nested horizontal scrollables.
pub(crate) fn selection_anchor_scope<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(SelectionAnchorScope {
        content: content.into(),
    })
}
pub(super) struct SelectionAnchorScope<'a, Message> {
    pub(super) content: Element<'a, Message>,
}
impl<Message> Widget<Message, Theme, Renderer> for SelectionAnchorScope<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        ) && let Some(pos) = cursor.position()
        {
            let bounds = layout.bounds();
            let rel = Point::new(pos.x - bounds.x, pos.y - bounds.y);
            set_selection_anchor_in_viewport(rel, bounds.size());
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn word_boundary_selection_works_for_cjk_cyrillic_and_latin() {
        let s = "Привет мир, hello_world 123!";
        let (a, b) = word_bounds_at(s, 2); // inside 'Привет'
        assert_eq!(&s[a..b], "Привет");

        let pos = s.find("hello_world").unwrap() + 3;
        let (a, b) = word_bounds_at(s, pos);
        assert_eq!(&s[a..b], "hello_world");
    }

    #[test]
    pub(super) fn split_spans_on_newlines_preserves_multiline() {
        let spans: Vec<Span<'_, ()>> = vec![
            Span::new("first line\nsecond "),
            Span::new("continued\n\nfourth"),
        ];
        let lines = split_spans_into_lines(&spans);
        let texts: Vec<&str> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(texts, vec!["first line", "second continued", "", "fourth"]);
    }

    #[test]
    pub(super) fn selection_snapshot_store_read_and_clear() {
        clear_selection_snapshot();
        assert!(current_selection_snapshot().is_none());

        CROSS_DRAG.with(|d| {
            store_selection_snapshot(
                &mut d.borrow_mut(),
                "hello world".to_string(),
                Point::new(120.0, 2400.0),
            );
        });
        let snap = current_selection_snapshot().expect("snapshot should be stored");
        assert_eq!(snap.text, "hello world");
        assert_eq!(snap.anchor, Point::new(120.0, 2400.0));
        assert!(snap.viewport_size.is_none());

        // Viewport-local remapping replaces scrolled content-space coordinates.
        set_selection_anchor_in_viewport(Point::new(220.0, 145.0), Size::new(800.0, 640.0));
        let mapped = current_selection_snapshot().expect("mapped snapshot should be stored");
        assert_eq!(mapped.anchor, Point::new(220.0, 145.0));
        assert_eq!(mapped.viewport_size, Some(Size::new(800.0, 640.0)));

        // Short or whitespace-only selections clear the snapshot.
        CROSS_DRAG.with(|d| {
            store_selection_snapshot(&mut d.borrow_mut(), " a ".to_string(), Point::new(10.0, 20.0));
        });
        assert!(current_selection_snapshot().is_none());

        // Two-character Unicode text is accepted.
        CROSS_DRAG.with(|d| {
            store_selection_snapshot(&mut d.borrow_mut(), "Да".to_string(), Point::new(30.0, 40.0));
        });
        let snap = current_selection_snapshot().expect("2-char selection should be stored");
        assert_eq!(snap.text, "Да");

        clear_selection_snapshot();
        assert!(current_selection_snapshot().is_none());
    }
}
