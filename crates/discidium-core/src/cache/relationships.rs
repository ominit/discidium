use discidium_model::{Relationship, RelationshipKind};

use super::*;

impl Cache {
    pub fn relationships(&self) -> Vec<(&User, RelationshipKind)> {
        let mut people: Vec<(&User, RelationshipKind)> = self
            .relationships
            .iter()
            .filter_map(|(id, kind)| Some((self.users.get(id)?, *kind)))
            .collect();
        people.sort_by_cached_key(|(user, _)| user.display_name().to_lowercase());
        people
    }

    pub(super) fn set_relationship(&mut self, relationship: &Relationship) {
        if let Some(user) = &relationship.user {
            self.users.insert(user.id, user.clone());
        }
        if relationship.kind == RelationshipKind::None {
            self.relationships.remove(&relationship.id);
        } else {
            self.relationships
                .insert(relationship.id, relationship.kind);
        }
    }
}

impl Cache {
    pub fn is_blocked(&self, user: UserId) -> bool {
        self.relationship(user) == Some(RelationshipKind::Blocked)
    }

    pub fn relationship(&self, user: UserId) -> Option<RelationshipKind> {
        self.relationships.get(&user).copied()
    }
}
