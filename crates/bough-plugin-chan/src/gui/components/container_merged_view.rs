use iced::widget::Id;
use iced::Element;

pub use crate::gui::components::PostStreamMessage;
pub use crate::model::session::MergedPostItem;

use crate::gui::components::post_stream_view::{PostStreamVariant, PostStreamView};
use crate::gui::components::ViewContext;
use crate::gui::iced_view::ChanIcedEvent;

pub const CONTAINER_SCROLLABLE_ID: &str = "container_scrollable";

pub fn container_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_card_{}", post_no))
}

pub fn container_post_body_card_id(post_no: u64) -> Id {
    Id::from(format!("container_post_body_card_{}", post_no))
}

pub fn container_gallery_post_card_id(post_no: u64) -> Id {
    Id::from(format!("container_gallery_post_card_{}", post_no))
}

pub struct ContainerMergedView;

impl ContainerMergedView {
    pub fn view<'a>(
        container_title: &'a str,
        child_thread_count: usize,
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        PostStreamView::view(
            PostStreamVariant::Container {
                container_title,
                child_thread_count,
            },
            ctx,
        )
    }

    pub fn render_screenshot_element<'a>(
        post_nos: &[u64],
        ctx: ViewContext<'a, '_>,
    ) -> Element<'a, ChanIcedEvent> {
        PostStreamView::render_screenshot_element(
            PostStreamVariant::Container {
                container_title: "",
                child_thread_count: 0,
            },
            post_nos,
            ctx,
        )
    }
}
