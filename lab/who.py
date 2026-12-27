import json,sys
P=[('lab','Alex',False,0),('b','Robin',True,1),('c','Sam',True,4),('d','Kim',True,6),('e','Noor',False,9)]
json.dump(dict(account=dict(main='lab',room=6,people=[dict(id=i,name=n,has_pin=p,manages_addons=True,locked=False,avatar=a,gravatar=None) for i,n,p,a in P])),open(sys.argv[1]+'/profiles.json','w'))
f=sys.argv[1]+'/core/profile.json'; p=json.load(open(f)); t='2026-12-27T00:00:00.000Z'
p['auth']=dict(key='lab-key',user=dict(_id='lab',email='alex@example.com',avatar=None,lastModified=t,dateRegistered=t,trakt=None,premium_expire=None,gdpr_consent={'tos':True,'privacy':True,'marketing':False,'from':'lab'})); json.dump(p,open(f,'w'))
for k in ('library','library_recent'):
    f=f'{sys.argv[1]}/core/{k}.json'; l=json.load(open(f)); l['uid']='lab'; json.dump(l,open(f,'w'))
