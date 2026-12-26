use crate::keys::{Press, meaning};
use iced::advanced::layout::{Limits, Node};
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, mouse, overlay, renderer, text};
use iced::widget::text_input::{self, Value};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, keyboard, touch};

type InputState = text_input::State<<Renderer as text::Renderer>::Paragraph>;

/// Wraps the search field so that the launcher's keys work while it keeps the focus.
pub struct Field<'a, Message> {
    input: Element<'a, Message>,
    value: Value,
    on_press: Box<dyn Fn(Press) -> Message + 'a>,
}

impl<'a, Message> Field<'a, Message> {
    pub fn new(
        input: impl Into<Element<'a, Message>>,
        value: &str,
        on_press: impl Fn(Press) -> Message + 'a,
    ) -> Field<'a, Message> {
        Field {
            input: input.into(),
            value: Value::new(value),
            on_press: Box::new(on_press),
        }
    }

    fn has_selection(&self, tree: &Tree) -> bool {
        match &tree.children[0].state {
            tree::State::Some(state) => state
                .downcast_ref::<InputState>()
                .is_some_and(|input| input.cursor().selection(&self.value).is_some()),
            tree::State::None => false,
        }
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Field<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.input.as_widget().size()
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.input)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.input));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &Limits) -> Node {
        let input = self.input.as_widget_mut();
        let node = input.layout(&mut tree.children[0], renderer, limits);
        Node::with_children(node.size(), vec![node])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for layout in layout.children() {
            let input = self.input.as_widget_mut();
            input.operate(&mut tree.children[0], layout, renderer, operation);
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
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                physical_key,
                modifiers,
                ..
            }) => {
                let selected = self.has_selection(tree);
                if let Some(press) = meaning(key, *physical_key, *modifiers, selected) {
                    shell.publish((self.on_press)(press));
                    shell.capture_event();
                    return;
                }
            }
            // The field would give up the focus.
            Event::Mouse(mouse::Event::ButtonPressed(_)) if !cursor.is_over(layout.bounds()) => {
                return;
            }
            Event::Touch(touch::Event::FingerPressed { position, .. })
                if !layout.bounds().contains(*position) =>
            {
                return;
            }
            _ => {}
        }
        for layout in layout.children() {
            self.input.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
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
        for layout in layout.children() {
            self.input.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                layout,
                cursor,
                viewport,
            );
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
        let input = self.input.as_widget();
        layout
            .children()
            .next()
            .map_or_else(Default::default, |layout| {
                input.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
            })
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.input.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next()?,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message: 'a> From<Field<'a, Message>> for Element<'a, Message> {
    fn from(field: Field<'a, Message>) -> Self {
        Element::new(field)
    }
}
