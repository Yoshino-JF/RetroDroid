    // Inserted into a private build of Jit::Impl. Use normal block lookup
    // and compilation without entering the translated guest block.
    static int WarmOne(void* owner,std::uint64_t key){
        auto& self=*static_cast<Impl*>(owner);
        const IR::LocationDescriptor descriptor{key};
        const A32::LocationDescriptor loc{descriptor};
        if(self.jit_interface->IsExecuting() || loc.UniqueHash()!=key ||
           loc.SingleStepping() || loc.EFlag() || loc.PC()<0x100000 || loc.PC()>=0x60a5a8 ||
           (loc.PC() & (loc.TFlag()?1u:3u)) ||
           !self.conf.callbacks->MemoryReadCode(loc.PC() & ~3u))return -2;
#if defined(__ANDROID__)
        struct SizeQuery : AddressSpace {
            static auto remaining(){return &SizeQuery::GetRemainingSize;}
        };
        auto& space=self.current_address_space;
        if(space.Get(descriptor))return 256;
        if((space.*SizeQuery::remaining())()<8*1024*1024)return -3;
        if(!space.GetOrEmit(descriptor))return -4;
#else
        if(self.emitter.GetBasicBlock(descriptor))return 256;
        if(self.block_of_code.SpaceRemaining()<8*1024*1024)return -3;
        self.GetBasicBlock(descriptor);
#endif
        return 1;
    }
