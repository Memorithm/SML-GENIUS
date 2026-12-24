#!/usr/bin/env python3
"""Bounded proof of cluster-to-original lineage; no rights or split admission.
Real DataTrove cluster IDs are ephemeral. Canonical component identities derive
from the frozen original record identities; removal never drops provenance.
"""
import struct
from datatrove_rank_guard import canonical,digest,verify_filter,require


def decode_clusters(raw,doc_count):
    require(isinstance(raw,bytes) and len(raw)%8==0 and len(raw)<=8*doc_count,'cluster artifact size')
    pairs=list(struct.iter_unpack('<II',raw))
    require(all(i<doc_count for i,_ in pairs),'cluster ordinal out of range')
    require(all(x[0]<y[0] for x,y in zip(pairs,pairs[1:])),'cluster ordinals not strictly ordered')
    return pairs


def verify_cluster_lineage(expected,roster_pin,observed,removal_receipts,removals,retained,cluster_artifacts,cluster_receipts):
    filtered=verify_filter(expected,roster_pin,observed,removal_receipts,removals,retained)
    ranks=expected['ranks'];domain=set(range(len(ranks)))
    for mapping in (cluster_artifacts,cluster_receipts):
        require(isinstance(mapping,dict) and set(mapping)==domain and all(type(k) is int for k in mapping),'missing/extra cluster rank')
    members={};covered=set();retained_ids=set(filtered['retained_ids']);removed_ids={d['id'] for r in ranks for d in r['documents']}-retained_ids
    for rank in ranks:
        i=rank['rank'];raw=cluster_artifacts[i];pairs=decode_clusters(raw,len(rank['documents']))
        expected_receipt={'schema':'SML_DATATROVE_CLUSTER_R1','roster_sha256':roster_pin,'rank':i,'rank_sha256':digest(canonical(rank)),
                          'cluster_sha256':digest(raw),'entries':len(pairs),'completed':True,'status':'cluster_members' if pairs else 'explicit_empty'}
        require(cluster_receipts[i]==expected_receipt,'cluster receipt mismatch')
        for ordinal,cluster in pairs:
            record=rank['documents'][ordinal];identity=(record['id'],record['record_sha256'])
            require(identity not in covered,'duplicate global cluster member');covered.add(identity)
            members.setdefault(cluster,[]).append(identity)
    components=[]
    for cluster,identities in members.items():
        require(len(identities)>=2,'singleton/partial cluster metadata')
        identities.sort();members_ids={x[0] for x in identities};keep=members_ids&retained_ids
        require(len(keep)==1,'a cluster must retain exactly one original')
        components.append({'component_sha256':digest(canonical(identities)),'upstream_cluster':cluster,'keeper_id':next(iter(keep)),
                           'originals':[{'id':i,'record_sha256':h} for i,h in identities]})
    require(removed_ids <= {d['id'] for c in components for d in c['originals']},'removed record has no lineage')
    components.sort(key=lambda c:c['component_sha256'])
    return {'schema':'SML_DATATROVE_CLUSTER_LINEAGE_R1','roster_sha256':roster_pin,'components':components,'retained_count':len(retained_ids),
            'removed_count':len(removed_ids),'rights_admitted':False,'split_admitted':False,'training_started':False}


def make_cluster_receipt(pin,rank,raw,*,completed):
    require(completed is True,'cluster processing incomplete');pairs=decode_clusters(raw,len(rank['documents']))
    return {'schema':'SML_DATATROVE_CLUSTER_R1','roster_sha256':pin,'rank':rank['rank'],'rank_sha256':digest(canonical(rank)),
            'cluster_sha256':digest(raw),'entries':len(pairs),'completed':True,'status':'cluster_members' if pairs else 'explicit_empty'}
