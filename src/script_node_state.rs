//! Joint unpublished node-record and per-node state backing admission.
use super::*;

#[derive(Default)]
pub(super) struct Growth {
    nodes: crate::html::Backing,
    sets: node_sets::Growth,
}

fn minimum<T>(values:&Vec<T>,required:usize)->Result<usize,String> {
    required.saturating_sub(values.capacity()).checked_mul(size_of::<T>()).ok_or("DOM node-state backing overflow.".into())
}
impl Bridge<'_> {
    /// Refuse new nodes beyond the number that this document may have.
    pub(super) fn check_node_limit(&self,count:usize)->Result<(),String> {
        let used=self.doc.nodes.len().saturating_add(self.state.blank_frame_nodes);
        if used.saturating_add(count)>self.state.node_limit {return Err(format!("DOM appended-node limit reached ({} per document).",self.state.node_limit));}
        Ok(())
    }

    /// Create a node without a parent in storage from `prepare_main_nodes`.
    pub(super) fn add_main_node(&mut self,kind:NodeKind,namespace:crate::html::Namespace)->usize {
        self.doc.nodes.add(kind,namespace)
    }

    /// Create records that get their content later or stand for inert nodes.
    pub(super) fn add_empty_main_nodes(&mut self,count:usize) {
        for _ in 0..count {self.add_main_node(NodeKind::DocumentFragment,crate::html::Namespace::None);}
    }

    pub(super) fn main_node_minimum(&self,count:usize)->Result<usize,String> {
        if count==0 {return Ok(0);}
        let nodes=&self.doc.nodes;
        let required=nodes.len().checked_add(count).ok_or("DOM node count overflow.")?;
        let minima=[minimum(nodes,required)?,minimum(nodes.parents(),required)?,minimum(nodes.positions(),required)?,
            nodes.id_links().map_or(Ok(0),|links|minimum(links,required))?,self.state.node_sets_minimum(required)?];
        minima.into_iter().try_fold(0usize,|total,bytes|total.checked_add(bytes).ok_or("Joint DOM node-state backing overflow.".into()))
    }

    pub(super) fn prepare_main_nodes(&mut self,count:usize,available:usize)->Result<(Growth,usize),String> {
        if count==0 {return Ok((Growth::default(),0));}
        let old=&self.doc.nodes;
        let required=old.len().checked_add(count).filter(|&count|count<=NODE_HANDLES as usize)
            .ok_or("24-bit DOM node identity domain exhausted.")?;
        // Each list may grow into what the minimum of the others leaves.
        let mut costs=Costs{budget:available.checked_sub(self.main_node_minimum(count)?).ok_or("DOM retained joint node-state allowance exhausted.")?,..Costs::default()};
        let nodes=crate::html::Backing {
            nodes:costs.plan(old,required)?,
            parents:costs.plan(old.parents(),required)?,
            positions:costs.plan(old.positions(),required)?,
            id_links:match old.id_links() {Some(links)=>costs.plan(links,required)?,None=>None},
        };
        let set_budget=self.state.node_sets_minimum(required)?.checked_add(costs.budget).ok_or("DOM node bitmap allowance overflow.")?;
        let(sets,set_bytes,set_work,set_copies)=self.state.prepare_node_sets(required,set_budget)?;
        self.state.work(costs.records.checked_add(set_work).ok_or("DOM node-state movement overflow.")?)?;
        self.state.copies(costs.copies.checked_add(set_copies).ok_or("DOM node-state copy overflow.")?)?;
        Ok((Growth{nodes,sets},costs.bytes.checked_add(set_bytes).ok_or("DOM node-state backing overflow.")?))
    }

    pub(super) fn commit_main_nodes(&mut self,growth:Growth) {
        self.state.commit_node_sets(growth.sets);
        self.doc.nodes.grow(growth.nodes);
    }
}

/// What the growth of several lists may still use, and has used.
#[derive(Default)]
struct Costs {budget:usize,bytes:usize,records:usize,copies:usize}
impl Costs {
    fn plan<T>(&mut self,values:&Vec<T>,required:usize)->Result<Option<Vec<T>>,String> {
        let available=self.budget.checked_add(minimum(values,required)?).ok_or("DOM node-state backing overflow.")?;
        let usable=(NODE_HANDLES as usize).saturating_sub(values.capacity()).checked_mul(size_of::<T>())
            .ok_or("DOM node-state representation backing overflow.")?;
        let added=required.saturating_sub(values.len());
        let(next,bytes)=retained_storage::grow(values,added,available.min(usable))?;
        let records=added.checked_add(if next.is_some(){values.len()}else{0}).ok_or("DOM node-state movement overflow.")?;
        self.budget=available-bytes;
        self.bytes=self.bytes.checked_add(bytes).ok_or("DOM node-state backing overflow.")?;
        self.records=self.records.checked_add(records).ok_or("DOM node-state movement overflow.")?;
        self.copies=records.checked_mul(size_of::<T>()).and_then(|bytes|bytes.checked_add(self.copies)).ok_or("DOM node-state copy work overflow.")?;
        Ok(next)
    }
}
