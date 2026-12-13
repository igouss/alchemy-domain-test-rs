//! The members of a club and the seats they hold (upstream's
//! `test/fixtures/Club.model.ts`), the model `Relation.test.ts` verifies.

use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Message, Model, act, rule, story,
};

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) enum MemberState {
    #[default]
    Out,
    Seated {
        seat: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum MemberEvent {
    Joined { seat: String },
    Left,
}

/// A member, and the seat they hold. A decision records on it: it decides nothing alone.
#[derive(Block)]
pub(crate) struct Member;

impl Aggregate for Member {
    type State = MemberState;
    type Event = MemberEvent;
    type Commands = ();
    fn evolve(_: MemberState, event: &MemberEvent, _: &Envelope<'_>) -> MemberState {
        match event {
            MemberEvent::Joined { seat } => MemberState::Seated { seat: seat.clone() },
            MemberEvent::Left => MemberState::Out,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub(crate) enum SeatState {
    #[default]
    Free,
    Taken {
        member: String,
    },
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum SeatEvent {
    SeatTaken { member: String },
    SeatFreed,
}

pub(super) fn seat_evolve(event: &SeatEvent) -> SeatState {
    match event {
        SeatEvent::SeatTaken { member } => SeatState::Taken { member: member.clone() },
        SeatEvent::SeatFreed => SeatState::Free,
    }
}

/// A seat, and the member in it.
#[derive(Block)]
pub(super) struct Seat;

impl Aggregate for Seat {
    type State = SeatState;
    type Event = SeatEvent;
    type Commands = ();
    fn evolve(_: SeatState, event: &SeatEvent, _: &Envelope<'_>) -> SeatState {
        seat_evolve(event)
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) struct NotFree;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) struct NotSeated;

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotFree)]
pub(super) struct JoinClub {
    pub member: String,
    pub seat: String,
}

/// A member who is out takes a free seat: both are recorded, or neither.
pub(super) struct Join;

impl Decision for Join {
    type Command = JoinClub;
    type Reads = (Slot<Member>, Slot<Seat>);
    fn reads(command: &JoinClub) -> (String, String) {
        (command.member.clone(), command.seat.clone())
    }
    fn decide((member, seat): &mut Self::Reads, _: &JoinClub, _: &Cx<'_>) -> Result<(), NotFree> {
        if *member.state() != MemberState::Out || *seat.state() != SeatState::Free {
            return Err(NotFree);
        }
        let (member_id, seat_id) = (member.id().to_string(), seat.id().to_string());
        member.record(MemberEvent::Joined { seat: seat_id });
        seat.record(SeatEvent::SeatTaken { member: member_id });
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &JoinClub) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotSeated)]
pub(super) struct LeaveClub {
    pub member: String,
    pub seat: String,
}

/// A member gives up the seat they hold.
pub(super) struct Leave;

impl Decision for Leave {
    type Command = LeaveClub;
    type Reads = (Slot<Member>, Slot<Seat>);
    fn reads(command: &LeaveClub) -> (String, String) {
        (command.member.clone(), command.seat.clone())
    }
    fn decide(
        (member, seat): &mut Self::Reads,
        _: &LeaveClub,
        _: &Cx<'_>,
    ) -> Result<(), NotSeated> {
        match member.state() {
            MemberState::Seated { seat: held } if held == seat.id() => {}
            _ => return Err(NotSeated),
        }
        member.record(MemberEvent::Left);
        seat.record(SeatEvent::SeatFreed);
        Ok(())
    }
    fn reply(_: &Self::Reads, _: &LeaveClub) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
#[command(rejection = NotSeated)]
pub(super) struct ClearSeat {
    pub seat: String,
}

/// Frees a seat and tells nobody: the member in it still says they hold it.
pub(super) struct Clear;

impl Decision for Clear {
    type Command = ClearSeat;
    type Reads = Slot<Seat>;
    fn reads(command: &ClearSeat) -> String {
        command.seat.clone()
    }
    fn decide(seat: &mut Slot<Seat>, _: &ClearSeat, _: &Cx<'_>) -> Result<(), NotSeated> {
        if *seat.state() == SeatState::Free {
            return Err(NotSeated);
        }
        seat.record(SeatEvent::SeatFreed);
        Ok(())
    }
    fn reply(_: &Slot<Seat>, _: &ClearSeat) {}
}

/// Whether a member who holds a seat is the one in it: upstream's
/// `AMemberIsInTheirSeat`, over a seat or a bench.
pub(super) fn a_member_is_in_their_seat(
    member: &MemberState,
    seat: &str,
    state: &SeatState,
    id: &str,
) -> bool {
    match member {
        MemberState::Seated { seat: held } if held == seat => {
            matches!(state, SeatState::Taken { member } if member == id)
        }
        _ => true,
    }
}

/// The members of a club and the seats they hold: each side says the same.
pub(super) fn club() -> Model {
    Model::builder("Club")
        .aggregate(Member)
        .aggregate(Seat)
        .decision(Join)
        .decision(Leave)
        .relation(
            "AMemberIsInTheirSeat",
            (Member, Seat),
            rule!(|(member, seat)| {
                a_member_is_in_their_seat(member.state, seat.id(), seat.state, member.id())
            }),
        )
        .relation(
            "ATakenSeatHasItsMember",
            (Member, Seat),
            rule!(|(member, seat)| match seat.state {
                SeatState::Taken { member: holder } if holder == member.id() => {
                    matches!(member.state, MemberState::Seated { seat: held } if held == seat.id())
                }
                _ => true,
            }),
        )
        .build()
        .expect("the club is well defined")
}

/// The same club, with a weaker rule: a seated member's seat is taken, by
/// someone. It is true of every club that can be reached, and it is not
/// enough to prove itself.
pub(super) fn vague() -> Model {
    Model::builder("Vague")
        .aggregate(Member)
        .aggregate(Seat)
        .decision(Join)
        .decision(Leave)
        .relation(
            "ASeatedMembersSeatIsTaken",
            (Member, Seat),
            rule!(|(member, seat)| {
                match member.state {
                    MemberState::Seated { seat: held } if held == seat.id() => {
                        matches!(seat.state, SeatState::Taken { .. })
                    }
                    _ => true,
                }
            }),
        )
        .build()
        .expect("the club is well defined")
}

/// A club whose seats can be cleared from under their members.
pub(super) fn careless() -> Model {
    Model::builder("Careless")
        .aggregate(Member)
        .aggregate(Seat)
        .decision(Join)
        .decision(Clear)
        .relation(
            "AMemberIsInTheirSeat",
            (Member, Seat),
            rule!(|(member, seat)| {
                a_member_is_in_their_seat(member.state, seat.id(), seat.state, member.id())
            }),
        )
        .build()
        .expect("the club is well defined")
}

/// What callers send a club (upstream's `ClubApi`): two members, one seat.
#[story]
pub(super) fn joins_and_leaves() -> [alchemy_domain_test::verify::Action; 4] {
    [
        act(JoinClub { member: "m-1", seat: "s-1" }),
        act(JoinClub { member: "m-2", seat: "s-1" }),
        act(LeaveClub { member: "m-1", seat: "s-1" }),
        act(LeaveClub { member: "m-2", seat: "s-1" }),
    ]
}
