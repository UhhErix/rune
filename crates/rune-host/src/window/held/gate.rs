//! A request owns its completion until a matching present, failure or teardown.
#[derive(Default, Debug)]
#[doc(hidden)] pub enum Frame<T> {
    #[default]
    Empty,
    Presented((u32, u32)),
    Waiting(T),
}

#[doc(hidden)] pub enum Effect<T> {
    Draw,
    Release(T),
    Reject(T),
    None,
}

#[doc(hidden)] pub enum Event<T> {
    Reveal(T, (u32, u32), bool),
    Present(Option<(u32, u32)>),
}

impl<T> Frame<T> {
    #[doc(hidden)] pub fn step(&mut self, event: Event<T>) -> Effect<T> {
        match event {
            Event::Reveal(request, size, fresh) => match self {
                Self::Waiting(_) => Effect::Reject(request),
                Self::Presented(previous) if *previous == size && fresh => Effect::Release(request),
                _ => {
                    *self = Self::Waiting(request);
                    Effect::Draw
                }
            },
            Event::Present(size) => {
                let frame = size.map_or(Self::Empty, Self::Presented);
                match std::mem::replace(self, frame) {
                    Self::Waiting(request) if size.is_some() => Effect::Release(request),
                    Self::Waiting(request) => Effect::Reject(request),
                    _ => Effect::None,
                }
            }
        }
    }
}
/// Each attempted shell operation, including activation, can require rollback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)] pub enum Step {
    Minimize,
    Hide,
    RestoreStyle,
    List,
    Foreground,
    Uncloak,
    Rollback,
}

#[doc(hidden)] pub fn publish<E>(
    tray: bool,
    minimize: bool,
    list: bool,
    focus: bool,
    mut run: impl FnMut(Step) -> Result<(), E>,
) -> Result<(), E> {
    use Step::*;
    for (needed, step) in [
        (minimize, Minimize),
        (tray, Hide),
        (true, RestoreStyle),
        (list && !tray, List),
        (true, Uncloak),
        (focus && !tray && !minimize, Foreground),
    ] {
        if needed && let Err(error) = run(step) {
            run(Rollback)?;
            return Err(error);
        }
    }
    Ok(())
}
