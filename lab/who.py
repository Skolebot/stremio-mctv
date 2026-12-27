import json,sys
P=[('lab','Alex',False,0),('b','Robin',True,1),('c','Sam',True,4),('d','Kim',True,6),('e','Noor',False,9)]
json.dump(dict(account=dict(main='lab',room=6,people=[dict(id=i,name=n,has_pin=p,manages_addons=True,locked=False,avatar=a,gravatar=None) for i,n,p,a in P])),open(sys.argv[1]+'/profiles.json','w'))
