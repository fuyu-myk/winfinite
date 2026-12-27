use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, Widget, mouse, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, touch};

/// Shows the top middle of its content. The content keeps its own size, so nothing in it moves
/// while the island grows or shrinks around it.
pub struct Reveal<'a, Message> {
    content: Element<'a, Message>,
    size: Size,
    window: Size,
    is_active: bool,
}

impl<'a, Message> Reveal<'a, Message> {
    pub fn new(
        content: impl Into<Element<'a, Message>>,
        size: Size,
        window: Size,
    ) -> Reveal<'a, Message> {
        Reveal {
            content: content.into(),
            size,
            window,
            is_active: true,
        }
    }

    /// Content that is on its way out doesn't react any more.
    #[must_use]
    pub fn inactive(mut self) -> Self {
        self.is_active = false;
        self
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Reveal<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(self.window.width.into(), self.window.height.into())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, _: &Limits) -> Node {
        let limits = Limits::new(self.size, self.size);
        let content = self.content.as_widget_mut();
        let node = content.layout(&mut tree.children[0], renderer, &limits);
        let left = (self.window.width - self.size.width) / 2.0;
        Node::with_children(self.window, vec![node.move_to(Point::new(left, 0.0))])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for layout in layout.children().filter(|_| self.is_active) {
            let content = self.content.as_widget_mut();
            content.operate(&mut tree.children[0], layout, renderer, operation);
        }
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
        let is_press = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_))
                | Event::Touch(touch::Event::FingerPressed { .. })
        );
        // What is still covered can't be clicked.
        if is_press && !cursor.is_over(layout.bounds()) {
            return;
        }
        for content in layout.children().filter(|_| self.is_active) {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                content,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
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
        let Some(shown) = layout.bounds().intersection(viewport) else {
            return;
        };
        for content in layout.children() {
            renderer.with_layer(shown, |renderer| {
                let child = &tree.children[0];
                let widget = self.content.as_widget();
                widget.draw(child, renderer, theme, style, content, cursor, &shown);
            });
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
        let content = self.content.as_widget();
        let is_shown = self.is_active && cursor.is_over(layout.bounds());
        let child = layout.children().next().filter(|_| is_shown);
        child.map_or_else(Default::default, |layout| {
            content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
        })
    }
}

impl<'a, Message: 'a> From<Reveal<'a, Message>> for Element<'a, Message> {
    fn from(reveal: Reveal<'a, Message>) -> Self {
        Element::new(reveal)
    }
}
