//! Named patches: a patch is a user-named group of face (triangle) indices.
//! TOR-01-38BVSPM / TOR-01-HVR247g.

#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub name: String,
    pub face_indices: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PatchSet {
    pub patches: Vec<Patch>,
}

impl PatchSet {
    /// Names the given selection (a single face, via a click, or a contiguous range, via a
    /// box-select stand-in) as a new patch.
    pub fn name_patch(&mut self, selected: &[u32], name: &str) -> &Patch {
        self.patches.push(Patch {
            name: name.to_string(),
            face_indices: selected.to_vec(),
        });
        self.patches.last().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOR-01-38BVSPM: naming a single selected face produces a patch with exactly that one
    /// face.
    #[test]
    fn test_name_single_selection_as_patch() {
        let mut patches = PatchSet::default();
        patches.name_patch(&[42], "inlet");
        assert_eq!(patches.patches.len(), 1);
        assert_eq!(patches.patches[0].name, "inlet");
        assert_eq!(patches.patches[0].face_indices, vec![42]);
    }

    /// TOR-01-HVR247g: a box-select (here, a contiguous index range standing in for a 3D box
    /// selection) names one patch with exactly the selected face count.
    #[test]
    fn test_name_range_selection_as_one_patch() {
        let mut patches = PatchSet::default();
        let box_selected: Vec<u32> = (100..150).collect(); // 50 faces
        patches.name_patch(&box_selected, "wing");
        assert_eq!(patches.patches.len(), 1);
        assert_eq!(patches.patches[0].face_indices.len(), 50);
    }
}
