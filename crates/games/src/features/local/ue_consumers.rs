use super::{Context, LoaderReview, Package, Plan, Refusal, Root, check, check_loader, place};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Consumer {
    PalSchema,
    SwapJson,
    Reunion,
}

fn palworld(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(1623730), "Pal/Binaries/Win64/Palworld-Win64-Shipping.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn rebirth(context: &Context<'_>) -> Result<(), Refusal> {
    match (context.reviewed.app, context.reviewed.executable.as_str()) {
        (Some(2909400), "End/Binaries/Win64/ff7rebirth_.exe") => Ok(()),
        _ => Err(Refusal::WrongVariant),
    }
}

fn review(
    consumer: Consumer,
    context: &Context<'_>,
    reviewed: &[LoaderReview<Consumer>],
) -> Result<(), Refusal> {
    let review = reviewed
        .iter()
        .find(|review| review.selected == consumer)
        .ok_or(Refusal::MissingLoader)?;
    check_loader(review, context)
}

pub fn plan(
    context: Context<'_>,
    low_to_high: &[(Consumer, Package<'_>)],
    reviewed_consumers: &[LoaderReview<Consumer>],
) -> Result<Plan, Refusal> {
    check(&context)?;

    let mut files = Vec::new();

    for (consumer, package) in low_to_high.iter().filter(|(_, package)| package.enabled) {
        match consumer {
            Consumer::PalSchema => {
                palworld(&context)?;
                review(*consumer, &context, reviewed_consumers)?;
                for member in package.members {
                    files.push(place(
                        package,
                        member,
                        Root::Install,
                        super::join("Pal/Binaries/Win64/ue4ss/Mods", member.path.as_str())?,
                    ));
                }
            }
            Consumer::SwapJson => {
                palworld(&context)?;
                review(*consumer, &context, reviewed_consumers)?;
                for member in package.members {
                    files.push(place(
                        package,
                        member,
                        Root::Install,
                        super::join("Pal/Content/Paks/~mods", member.path.as_str())?,
                    ));
                }
            }
            Consumer::Reunion => {
                rebirth(&context)?;
                review(*consumer, &context, reviewed_consumers)?;
                for member in package.members {
                    let stripped = super::strip_prefix(&member.path, "wrapper")
                        .unwrap_or(member.path.as_str());
                    let stripped = super::rel(stripped)?;
                    let unit = super::components(&stripped)[0];
                    let rest = super::strip_prefix(&stripped, unit).unwrap_or("");
                    files.push(place(
                        package,
                        member,
                        Root::Install,
                        super::join(&format!("End/Mods/{unit}"), rest)?,
                    ));
                }
            }
        }
    }

    Ok(Plan {
        files,
        effects: Vec::new(),
        intent: (),
    })
}
