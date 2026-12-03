// SPDX-License-Identifier: GPL-3.0-only
// https://rustc-dev-guide.rust-lang.org/const-eval/interpret.html
use super::UseCollector;
use rustc_abi::Size;
use rustc_middle::mir::ConstValue;
use rustc_middle::mir::interpret::{AllocId, GlobalAlloc, Scalar, alloc_range};
use rustc_middle::ty::{self, Ty, TypeVisitableExt};

enum StoredReference {
    Thin(Scalar),
    Slice {
        allocation: AllocId,
        offset: Size,
        length: u64,
    },
    WithoutAllocation,
}

enum UnloadableReference {
    NotInMemory,
    Unreadable,
    MetadataOtherThanLength,
    LengthHoldsAPointer,
}

impl<'tcx> UseCollector<'_, 'tcx> {
    fn holds_definitions(ty: Ty<'tcx>) -> bool {
        (ty.walk().filter_map(rustc_middle::ty::GenericArg::as_type)).any(|component| {
            matches!(
                component.kind(),
                ty::Adt(..) | ty::Ref(..) | ty::RawPtr(..) | ty::FnPtr(..) | ty::Dynamic(..)
            )
        })
    }

    pub fn use_value(&mut self, value: ConstValue, ty: Ty<'tcx>) {
        if !Self::holds_definitions(ty) {
            return;
        }
        match ty.kind() {
            ty::FnDef(..) | ty::Closure(..) | ty::Coroutine(..) | ty::CoroutineClosure(..) => {}
            ty::FnPtr(..) => {
                if let ConstValue::Scalar(Scalar::Ptr(address, _)) = value {
                    self.use_allocation(address.provenance.alloc_id());
                }
            }
            _ if ty.has_non_region_param() => self.use_undecoded(value, ty),
            ty::Adt(..) | ty::Tuple(..) | ty::Array(..) => self.use_aggregate(value, ty),
            ty::Ref(_, pointee, _) | ty::RawPtr(pointee, _) => self.use_pointer(value, *pointee),
            _ => self.use_undecoded(value, ty),
        }
    }

    fn use_aggregate(&mut self, value: ConstValue, ty: Ty<'tcx>) {
        let tcx = self.tcx();
        let Some(destructured) = tcx.try_destructure_mir_constant_for_user_output(value, ty) else {
            self.use_undecoded(value, ty);
            return;
        };
        if let ty::Adt(adt, _) = ty.kind() {
            match destructured.variant {
                Some(variant) if adt.is_enum() => self.construct(*adt, adt.variant(variant).def_id),
                Some(_) | None => {
                    let _added = self.used.types.insert(adt.did());
                }
            }
        }
        for (field, field_ty) in destructured.fields {
            self.use_value(*field, *field_ty);
        }
    }

    fn use_pointer(&mut self, value: ConstValue, pointee: Ty<'tcx>) {
        match value {
            ConstValue::Scalar(Scalar::Ptr(address, _)) => {
                let (provenance, offset) = address.into_raw_parts();
                let allocation = provenance.alloc_id();
                let memory = matches!(
                    self.tcx().try_get_global_alloc(allocation),
                    Some(GlobalAlloc::Memory(_))
                );
                if memory && pointee.is_sized(self.tcx(), self.typing_env) {
                    if self.decoded.insert((allocation, offset, pointee)) {
                        self.use_value(
                            ConstValue::Indirect {
                                alloc_id: allocation,
                                offset,
                            },
                            pointee,
                        );
                    }
                } else {
                    self.use_allocation(allocation);
                }
            }
            ConstValue::Slice { alloc_id, meta } => {
                self.use_slice(alloc_id, Size::ZERO, meta, pointee);
            }
            ConstValue::Indirect { alloc_id, offset } => {
                match self.stored_reference(alloc_id, offset, pointee) {
                    Ok(StoredReference::Thin(address)) => {
                        self.use_pointer(ConstValue::Scalar(address), pointee);
                    }
                    Ok(StoredReference::Slice {
                        allocation,
                        offset,
                        length,
                    }) => self.use_slice(allocation, offset, length, pointee),
                    Ok(StoredReference::WithoutAllocation) => {}
                    Err(_unloadable) => self.use_undecoded(value, pointee),
                }
            }
            ConstValue::Scalar(Scalar::Int(_)) | ConstValue::ZeroSized => {}
        }
    }

    fn use_slice(&mut self, allocation: AllocId, offset: Size, length: u64, pointee: Ty<'tcx>) {
        match pointee.kind() {
            ty::Slice(element) => {
                if self.decoded.insert((allocation, offset, pointee)) {
                    let elements = Ty::new_array(self.tcx(), *element, length);
                    self.use_value(
                        ConstValue::Indirect {
                            alloc_id: allocation,
                            offset,
                        },
                        elements,
                    );
                }
            }
            _ => self.use_allocation(allocation),
        }
    }

    fn stored_reference(
        &self,
        allocation: AllocId,
        offset: Size,
        pointee: Ty<'tcx>,
    ) -> Result<StoredReference, UnloadableReference> {
        let tcx = self.tcx();
        let Some(GlobalAlloc::Memory(memory)) = tcx.try_get_global_alloc(allocation) else {
            return Err(UnloadableReference::NotInMemory);
        };
        let memory = memory.inner();
        let pointer_size = tcx.data_layout.pointer_size();
        let read = |at: Size, read_provenance: bool| {
            (memory.read_scalar(&tcx, alloc_range(at, pointer_size), read_provenance))
                .map_err(|_uninitialized_or_outside_the_allocation| UnloadableReference::Unreadable)
        };
        let address = read(offset, true)?;
        if pointee.is_sized(tcx, self.typing_env) {
            return Ok(StoredReference::Thin(address));
        }
        if !matches!(pointee.kind(), ty::Slice(_)) {
            return Err(UnloadableReference::MetadataOtherThanLength);
        }
        let Scalar::Int(length) = read(offset + pointer_size, false)? else {
            return Err(UnloadableReference::LengthHoldsAPointer);
        };
        Ok(match address {
            Scalar::Ptr(address, _) => {
                let (provenance, offset) = address.into_raw_parts();
                StoredReference::Slice {
                    allocation: provenance.alloc_id(),
                    offset,
                    length: length.to_target_usize(tcx),
                }
            }
            Scalar::Int(_) => StoredReference::WithoutAllocation,
        })
    }

    fn use_undecoded(&mut self, value: ConstValue, ty: Ty<'tcx>) {
        self.construct_every_variant(ty);
        match value {
            ConstValue::Scalar(Scalar::Ptr(pointer, _)) => {
                self.use_allocation(pointer.provenance.alloc_id());
            }
            ConstValue::Slice { alloc_id, .. } | ConstValue::Indirect { alloc_id, .. } => {
                self.use_allocation(alloc_id);
            }
            ConstValue::Scalar(Scalar::Int(_)) | ConstValue::ZeroSized => {}
        }
    }

    pub fn use_allocation(&mut self, allocation: AllocId) {
        if !self.allocations.insert(allocation) {
            return;
        }
        match self.tcx().try_get_global_alloc(allocation) {
            Some(GlobalAlloc::Function { instance }) => self.use_instance(instance),
            Some(GlobalAlloc::Static(definition)) => {
                let _added = self.used.items.insert(definition);
                let _added = self.used.const_evaluation_items.insert(definition);
            }
            Some(GlobalAlloc::Memory(memory)) => {
                let nested: Vec<AllocId> = (memory.inner().provenance().ptrs().values())
                    .map(|provenance| provenance.alloc_id())
                    .collect();
                for nested in nested {
                    self.use_allocation(nested);
                }
            }
            Some(GlobalAlloc::VTable(ty, predicates)) => {
                self.use_vtable(ty, predicates.principal());
            }
            Some(GlobalAlloc::TypeId { .. }) | None => {}
        }
    }
}
